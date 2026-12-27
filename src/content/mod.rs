//! Índice de contenido documental para `busca --texto`.
//!
//! Construido sobre Tantivy (índice invertido, snippets) con un `content.manifest`
//! que registra el sello de cada archivo indexado (mtime, tamaño, USN por archivo)
//! para sincronización incremental desde `names.idx`.
//!
//! Diseño ACA: contrato estrecho en `ContentIndex`, implementación sustituible.
//! El núcleo de RoyoFind depende solo del contrato, no de Tantivy directamente.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::extract::{self, ExtractionResult};
use crate::index::store::Snapshot;
use crate::platform;

use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::*;
use tantivy::Index;
use tantivy::IndexReader;
use tantivy::ReloadPolicy;

/// Resultado de una búsqueda en contenido.
#[derive(Debug, Clone)]
pub struct ContentHit {
    pub ruta: String,
    pub snippet: String,
}

/// Contrato del índice de contenido (ACA: interfaz bien definida, sustituible).
pub trait ContentIndex: Send + Sync {
    /// Añade o reemplaza un documento en el índice.
    fn add_document(&self, ruta: &str, texto: &str);
    /// Elimina un documento del índice.
    fn remove_document(&self, ruta: &str);
    /// Busca documentos que contengan la frase. Devuelve hasta `limite` hits.
    fn search(&self, frase: &str, limite: usize) -> Vec<ContentHit>;
    /// Guarda el índice y el manifiesto en disco.
    fn commit(&self) -> tantivy::Result<()>;
}

/// Índice de contenido basado en Tantivy con manifiesto de sellos.
pub struct TantivyContentIndex {
    index: Index,
    writer: Mutex<tantivy::IndexWriter>,
    reader: IndexReader,
    path_field: Field,
    body_field: Field,
    manifest_path: PathBuf,
    manifest: Mutex<HashMap<String, ContentStamp>>,
}

/// Sello de un archivo indexado: detecta cambios sin re-leer el archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ContentStamp {
    mtime_ms: i64,
    size: u64,
    usn: u64,
}

impl TantivyContentIndex {
    /// Abre o crea el índice de contenido en `dir`.
    pub fn open_or_create(dir: &Path) -> tantivy::Result<Arc<Self>> {
        let index_path = dir.join("content");
        std::fs::create_dir_all(&index_path)?;

        let index = match Index::open_in_dir(&index_path) {
            Ok(idx) => idx,
            Err(_) => {
                let mut sb = Schema::builder();
                sb.add_text_field("path", STRING | STORED);
                sb.add_text_field("body", TEXT | STORED);
                Index::create_in_dir(&index_path, sb.build())?
            }
        };
        let schema = index.schema();
        let path_field = schema
            .get_field("path")
            .expect("campo 'path' no encontrado en el esquema");
        let body_field = schema
            .get_field("body")
            .expect("campo 'body' no encontrado en el esquema");
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::OnCommit)
            .try_into()?;
        let writer: tantivy::IndexWriter = index.writer(50_000_000)?;

        let manifest_path = dir.join("content.manifest");
        let manifest = Self::load_manifest(&manifest_path)?;

        Ok(Arc::new(Self {
            index,
            writer: Mutex::new(writer),
            reader,
            path_field,
            body_field,
            manifest_path,
            manifest: Mutex::new(manifest),
        }))
    }

    /// Carga el manifiesto desde disco.
    fn load_manifest(path: &Path) -> tantivy::Result<HashMap<String, ContentStamp>> {
        let mut map = HashMap::new();
        if let Ok(data) = std::fs::read(path) {
            let text = String::from_utf8_lossy(&data);
            for line in text.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                if parts.len() >= 3 {
                    let ruta = parts[0].to_string();
                    let mtime_ms = parts[1].parse().unwrap_or(0);
                    let size = parts[2].parse().unwrap_or(0);
                    let usn = parts.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
                    map.insert(
                        ruta,
                        ContentStamp {
                            mtime_ms,
                            size,
                            usn,
                        },
                    );
                }
            }
        }
        Ok(map)
    }

    /// Guarda el manifiesto en disco (escritura atómica).
    fn save_manifest(&self) -> tantivy::Result<()> {
        let manifest = self.manifest.lock().unwrap();
        let mut lines: Vec<String> = manifest
            .iter()
            .map(|(ruta, stamp)| {
                format!(
                    "{}\t{}\t{}\t{}",
                    ruta, stamp.mtime_ms, stamp.size, stamp.usn
                )
            })
            .collect();
        lines.sort();
        let content = lines.join("\n");
        let tmp = self.manifest_path.with_extension("manifest.tmp");
        std::fs::write(&tmp, content)?;
        crate::platform::move_file_replace(tmp.as_os_str(), self.manifest_path.as_os_str())
            .map_err(|e| tantivy::TantivyError::from(std::io::Error::other(e.to_string())))?;
        Ok(())
    }

    /// Sincroniza el índice de contenido contra `names.idx` (instantánea de nombres).
    /// Solo re-indexa archivos cuya ruta, sello o contenido changedo.
    pub fn sync_from_snapshot(&self, snap: &Snapshot) -> tantivy::Result<usize> {
        let mut indexados = 0usize;
        let mut rutas_en_index = std::collections::HashSet::new();

        // Recorrer todos los registros vivos del índice de nombres.
        for i in 0..snap.live_count {
            if let Some(rec) = snap.live_record(i as usize) {
                let ruta =
                    platform::display_string(&platform::wtf8_to_os(&rec.orig).unwrap_or_default());
                rutas_en_index.insert(ruta.clone());

                // Solo indexar archivos de texto/documento (no binarios).
                let ext = rec.ext.to_lowercase();
                if !Self::debe_indexar_contenido(&ext) {
                    continue;
                }

                // Nunca abrir placeholders cloud (invariante #6).
                if rec.flags & crate::index::codec::FLAG_CLOUD != 0 {
                    continue;
                }

                // Verificar si el archivo cambió desde la última indexación.
                let changed = {
                    let manifest = self.manifest.lock().unwrap_or_else(|p| p.into_inner());
                    match manifest.get(&ruta) {
                        Some(stamp) => stamp.mtime_ms != rec.mtime_ms || stamp.size != rec.size,
                        None => true, // Nuevo archivo: indexar
                    }
                };
                if !changed {
                    continue;
                }

                // Extraer texto (aislado en proceso hijo).
                let should_record_stamp = match extract::extract_isolated(&ruta) {
                    ExtractionResult::Text(texto) => {
                        self.add_document(&ruta, &texto);
                        indexados += 1;
                        true
                    }
                    ExtractionResult::NoText => {
                        self.remove_document(&ruta);
                        true
                    }
                    ExtractionResult::Unreadable | ExtractionResult::Error(_) => {
                        // Dejar el documento anterior en el índice; se reintentará.
                        false
                    }
                };

                // Actualizar sello en el manifiesto solo si la extracción concluyó bien.
                if should_record_stamp {
                    let mut manifest = self.manifest.lock().unwrap_or_else(|p| p.into_inner());
                    manifest.insert(
                        ruta.clone(),
                        ContentStamp {
                            mtime_ms: rec.mtime_ms,
                            size: rec.size,
                            usn: 0, // USN no disponible en esta versión
                        },
                    );
                }
            }
        }

        // Eliminar documentos que ya no existen en names.idx.
        {
            let manifest = self.manifest.lock().unwrap();
            let rutas_indexadas: Vec<String> = manifest
                .keys()
                .filter(|&r| !rutas_en_index.contains(r))
                .cloned()
                .collect();
            drop(manifest);
            for ruta in rutas_indexadas {
                self.remove_document(&ruta);
                self.manifest.lock().unwrap().remove(&ruta);
            }
        }

        self.commit()?;
        self.save_manifest()?;
        Ok(indexados)
    }

    /// ¿Una extensión debe indexarse para contenido?
    fn debe_indexar_contenido(ext: &str) -> bool {
        matches!(
            ext,
            "txt"
                | "md"
                | "pdf"
                | "docx"
                | "xlsx"
                | "pptx"
                | "doc"
                | "xls"
                | "ppt"
                | "csv"
                | "tsv"
                | "json"
                | "xml"
                | "html"
                | "htm"
                | "rtf"
                | "log"
                | "ini"
                | "cfg"
                | "toml"
                | "tex"
        )
    }
}

impl ContentIndex for TantivyContentIndex {
    fn add_document(&self, ruta: &str, texto: &str) {
        let term = Term::from_field_text(self.path_field, ruta);
        let mut doc = Document::default();
        doc.add_text(self.path_field, ruta.to_string());
        doc.add_text(self.body_field, texto.to_string());
        let writer = self.writer.lock().unwrap_or_else(|p| p.into_inner());
        let _ = writer.delete_term(term);
        let _ = writer.add_document(doc);
    }

    fn remove_document(&self, ruta: &str) {
        let term = Term::from_field_text(self.path_field, ruta);
        let _ = self
            .writer
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .delete_term(term);
    }

    fn search(&self, frase: &str, limite: usize) -> Vec<ContentHit> {
        let searcher = self.reader.searcher();
        let parser = QueryParser::for_index(&self.index, vec![self.body_field]);
        let query = match parser.parse_query(frase) {
            Ok(q) => q,
            Err(_) => return Vec::new(),
        };

        let top_docs = searcher
            .search(&query, &TopDocs::with_limit(limite.min(100)))
            .unwrap_or_default();
        let mut hits = Vec::new();
        for (_, doc_address) in top_docs {
            let doc = searcher.doc(doc_address).unwrap();
            let ruta = doc
                .get_first(self.path_field)
                .and_then(|v| v.as_text().map(|s| s.to_string()))
                .unwrap_or_default();
            let texto = doc
                .get_first(self.body_field)
                .and_then(|v| v.as_text().map(|s| s.to_string()))
                .unwrap_or_default();
            let snippet = Self::generar_snippet(&texto, frase);
            hits.push(ContentHit { ruta, snippet });
        }
        hits
    }

    fn commit(&self) -> tantivy::Result<()> {
        self.writer.lock().unwrap().commit()?;
        Ok(())
    }
}

impl TantivyContentIndex {
    /// Genera un snippet alrededor de la primera ocurrencia de `frase` respetando límites UTF-8.
    fn generar_snippet(texto: &str, frase: &str) -> String {
        let floor_char = |s: &str, mut idx: usize| {
            idx = idx.min(s.len());
            while idx > 0 && !s.is_char_boundary(idx) {
                idx -= 1;
            }
            idx
        };
        let ceil_char = |s: &str, mut idx: usize| {
            idx = idx.min(s.len());
            while idx < s.len() && !s.is_char_boundary(idx) {
                idx += 1;
            }
            idx
        };
        let texto_lower = texto.to_lowercase();
        let frase_lower = frase.to_lowercase();
        if let Some(pos_lower) = texto_lower.find(&frase_lower) {
            let pos = if pos_lower <= texto.len() && texto.is_char_boundary(pos_lower) {
                pos_lower
            } else {
                // Mapeo aproximado por índice de carácter cuando to_lowercase cambia longitud en bytes.
                let char_idx = texto_lower[..pos_lower].chars().count();
                texto
                    .char_indices()
                    .nth(char_idx)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            };
            let inicio = floor_char(texto, pos.saturating_sub(60));
            let fin = ceil_char(texto, (pos + frase.len() + 60).min(texto.len()));
            let snippet = texto[inicio..fin].trim();
            if inicio > 0 {
                format!("…{}…", snippet)
            } else if fin < texto.len() {
                format!("{}…", snippet)
            } else {
                snippet.to_string()
            }
        } else {
            let fin = ceil_char(texto, texto.len().min(120));
            texto[..fin].to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debe_indexar_reconoce_extensiones_de_documento() {
        assert!(TantivyContentIndex::debe_indexar_contenido("pdf"));
        assert!(TantivyContentIndex::debe_indexar_contenido("docx"));
        assert!(TantivyContentIndex::debe_indexar_contenido("txt"));
        assert!(!TantivyContentIndex::debe_indexar_contenido("exe"));
        assert!(!TantivyContentIndex::debe_indexar_contenido("jpg"));
    }

    #[test]
    fn generacion_de_snippet_captura_contexto() {
        let texto = "Este es un documento largo sobre el informe PL0001 que se busca.";
        let snippet = TantivyContentIndex::generar_snippet(texto, "PL0001");
        assert!(snippet.contains("PL0001"));
    }

    #[test]
    fn generacion_de_snippet_sin_coincidencia_devuelve_vista_previa() {
        let texto = "Este es un documento de prueba sin la palabra buscada.";
        let snippet = TantivyContentIndex::generar_snippet(texto, "zzz");
        assert_eq!(
            snippet,
            "Este es un documento de prueba sin la palabra buscada."
        );
    }

    #[test]
    fn generacion_de_snippet_utf8_multibyte_no_hace_panic() {
        let texto = "áéíóúñ ".repeat(20) + "información técnica ñandú " + &"áéíóúñ ".repeat(20);
        let snippet = TantivyContentIndex::generar_snippet(&texto, "información");
        assert!(snippet.contains("información"));
    }

    #[test]
    fn add_document_reemplaza_sin_duplicar_y_devuelve_snippet() {
        let td = tempfile::tempdir().unwrap();
        let idx = TantivyContentIndex::open_or_create(td.path()).unwrap();
        let ruta = "C:\\Docs\\informe.txt";
        idx.add_document(ruta, "Primera versión con palabraalfa");
        idx.commit().unwrap();
        idx.add_document(ruta, "Segunda versión con palabrabeta");
        idx.commit().unwrap();
        idx.reader.reload().unwrap();

        assert!(idx.search("palabraalfa", 10).is_empty());
        let hits = idx.search("palabrabeta", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].ruta, ruta);
        assert!(hits[0].snippet.contains("palabrabeta"));
    }
}
