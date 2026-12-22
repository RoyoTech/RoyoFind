# RoyoFind — Especificación de la ventana de búsqueda

Referencia visual: [`docs/ui/mockup.png`](ui/mockup.png).  
Objetivo: ventana utilitaria de una sola tarea, usable por personas sin conocimientos técnicos, en español, sin consola ni configuración visible.

## Ventana

- Tamaño lógico por defecto: 960 × 640 px, redimensionable; mínimo 860 × 560.
- Estilo nativo Windows 11 claro (Fluent sobrio), sin barra lateral, sin panel de configuración, sin decoración.
- Barra de título: icono de lupa en cuadrado azul redondeado + **RoyoFind**; botones minimizar, maximizar y cerrar estándar.

## Zonas y controles (de arriba abajo)

1. **Campo de búsqueda**
   - Ocupa todo el ancho con margen de 22–24 px.
   - Icono de lupa a la izquierda, texto de consulta (ejemplo `PL0001`), botón `✕` para limpiar a la derecha.
   - Foco visible: borde/anillo azul de 2 px.
   - Tipografía ~18–20 px; placeholder `Buscar archivos por nombre…`.
   - Atajos: `Ctrl+F` enfoca, `Esc` limpia, flechas ↑/↓ navegan resultados, `Enter` abre el seleccionado.

2. **Fila de alcance y opciones**
   - Izquierda: etiqueta `Buscar en:` + desplegable con icono de carpeta. Opciones: `Todo (perfil y proyectos)` cuando hay raíz extra configurada, o `Todo (perfil)` por defecto; raíces concretas si el usuario las define.
   - En el MVP (misión 1) el checkbox **Buscar dentro de los archivos (PDF, Word, texto)** no se muestra (se habilita en la fase de contenido F3). Cuando exista, irá junto al desplegable, marcado por defecto si el índice de contenido está listo.

3. **Pestañas de tipo de archivo**
   - `Todo | PDF | Word | Texto`, con separadores verticales finos; la activa lleva texto en negrita y subrayado azul.
   - `Todo` incluye todos los tipos indexados. En el MVP los filtros actúan por extensión del nombre.

4. **Cabecera de columnas**
   - `Tamaño` y `Modificado` en gris, alineadas a la derecha sobre sus columnas de datos. La zona izquierda no necesita cabecera.

5. **Lista de resultados**
   - Filas de altura uniforme (~64–72 px), con icono de tipo (PDF rojo, Word azul, texto gris), nombre del archivo en semibold con las coincidencias resaltadas en azul claro, y debajo solo la carpeta contenedora en gris (~12 px) con elipsis media consistente (`…`).
   - A la derecha: tamaño en formato español (`2,4 MB`, `956 KB`) y fecha `dd/mm/aaaa`, alineados en columnas fijas iguales en todas las filas.
   - La fila seleccionada lleva fondo azul muy claro (`#E8F1FB`) y barra de acento azul a la izquierda; muestra botones discretos `Abrir` y `Carpeta`. El resto de filas mantiene reservada la columna de acciones para que no salten las columnas de tamaño/fecha.
   - Barra de desplazamiento vertical fina y única dentro del área de la lista, de la cabecera al pie, sin invadir texto ni la barra de estado.
   - Doble clic sobre una fila abre el archivo; `Carpeta` abre el explorador con el archivo seleccionado; `Enter` hace lo mismo que doble clic.
   - El resaltado de coincidencia en la fila seleccionada debe conservar contraste suficiente.

6. **Barra de estado**
   - Izquierda: `Mostrando N de M · Doble clic para abrir` (por ejemplo `Mostrando 5 de 37 · Doble clic para abrir`).
   - Derecha: check verde + `Índice al día · 520.000 archivos`; mientras se actualiza: indicador discreto `Actualizando índice…` (sin modal bloqueante).
   - Margen lateral alineado con la lista (~22–24 px) y aire inferior de 10–12 px.

## Colores y tipografía

- Tipografía: Segoe UI Variable / sans-serif del sistema.
- Fondos: `#F3F4F6` ventana, `#FFFFFF` filas y campo; texto principal `#1F2328`; secundario `#6B7280`; separadores `#DDE1E6`; acento `#0F6CBD` / `#005FB8`.
- Semánticos: PDF rojo, Word azul, texto gris, carpeta amarilla, estado correcto verde.
- Escala: búsqueda 18–20 px; nombres 14–15 px semibold; metadatos y pestañas 13–14 px; rutas y cabeceras 11–12 px; pie 12 px. Sin degradados, sin glassmorphism, sin sombras decorativas.

## Estados obligatorios

- **Primer arranque sin índice:** ventana con progreso de indexación automática (“Preparando el índice… N archivos encontrados”), sin pedir consola ni administrador; al terminar, habilita la búsqueda.
- **Búsqueda en curso / resultados:** actualización en vivo con debounce breve; `Mostrando N de M`.
- **Sin resultados:** mensaje claro en español con sugerencia (`Prueba con otra palabra o revisa los filtros`).
- **Índice desactualizado:** aviso discreto en el pie; el watcher actualiza en ≤ 2 s.
- **Error de índice:** mensaje legible y acción `Reconstruir índice`; nunca un stacktrace.

## Fuera de la GUI del MVP

- Configuración visual de raíces/exclusiones (se edita `%APPDATA%\RoyoFind\config.toml` o se deja el valor por defecto).
- Bandeja del sistema, autostart con Windows, instalador firmado, búsqueda en contenido y snippets (fase posterior).
