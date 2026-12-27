//! Solo el texto de las celdas de hoja de cálculo, no el texto de fórmulas ni los índices de
//! cadenas compartidas. Reutilizado de WinRust (`common/src/extract/worksheet.rs`, commit
//! `73cb6e783443ab657b5b7c06c7522706a1bf5e4f`, MIT OR Apache-2.0, © 2026 Lemxy).
//!
//! Véase `docs/REUTILIZACION.md` (R-01).

use quick_xml::{events::Event, Reader};

pub(super) fn inline_text(xml: &str, out: &mut String) -> Option<()> {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0usize;
    let (mut cell, mut inline, mut rich, mut text) = (None, None, None, None);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                depth += 1;
                match e.local_name().as_ref() {
                    b"c" if cell.is_none() => {
                        let inline_cell = e
                            .try_get_attribute("t")
                            .ok()?
                            .is_some_and(|a| a.value.as_ref() == b"inlineStr");
                        if inline_cell {
                            cell = Some(depth);
                        }
                    }
                    b"is" if cell == Some(depth - 1) => inline = Some(depth),
                    b"r" if inline == Some(depth - 1) => rich = Some(depth),
                    b"t" if inline == Some(depth - 1) || rich == Some(depth - 1) => {
                        text = Some(depth)
                    }
                    _ => {}
                }
            }
            Event::End(_) => {
                if text == Some(depth) {
                    text = None;
                }
                if rich == Some(depth) {
                    rich = None;
                }
                if inline == Some(depth) {
                    // Los fragmentos de texto enriquecido en una celda pueden partir una palabra.
                    // Las celdas separadas, no los fragmentos.
                    out.push('\n');
                    inline = None;
                }
                if cell == Some(depth) {
                    cell = None;
                }
                depth = depth.checked_sub(1)?;
            }
            Event::Text(e) if text.is_some() => out.push_str(&e.xml10_content().ok()?),
            Event::CData(e) if text.is_some() => out.push_str(&e.decode().ok()?),
            Event::GeneralRef(e) if text.is_some() => {
                if let Ok(Some(c)) = e.resolve_char_ref() {
                    out.push(c);
                } else {
                    out.push_str(quick_xml::escape::resolve_xml_entity(&e.decode().ok()?)?);
                }
            }
            Event::Eof => return (depth == 0).then_some(()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celdas_inline_str_y_filas_vacías() {
        let xml = "<sheetData><row><c t='inlineStr'><is><t>Hola</t></is></c><c t='inlineStr'><is><t>Mundo</t></is></c></row></sheetData>";
        let mut out = String::new();
        inline_text(xml, &mut out).unwrap();
        assert_eq!(out, "Hola\nMundo\n");
    }

    #[test]
    fn texto_riquecido_no_palabras_partidas() {
        let xml = "<sheetData><row><c t='inlineStr'><is><r><t>Win</t></r><r><t>Rust</t></r></is></c></row></sheetData>";
        let mut out = String::new();
        inline_text(xml, &mut out).unwrap();
        assert_eq!(out, "WinRust\n");
    }
}
