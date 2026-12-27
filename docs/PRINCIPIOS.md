# Marco conceptual de ingeniería de RoyoFind

Registro canónico en el proyecto del marco entregado por el propietario. Se aplica transversalmente a la arquitectura, las decisiones técnicas y la delegación de misiones, **sin convertirlo artificialmente en módulos de software ni introducir burocracia innecesaria**.

## II — Ingeniería de Intención

Es la disciplina que busca transformar la intención humana en resultados concretos, coherentes y verificables, otorgando autonomía al agente inteligente para resolver su implementación.

El propietario establece el propósito, los fundamentos, las restricciones y los resultados esperados. El constructor ejerce su criterio técnico para determinar cómo alcanzarlos.

## POI — Prompting Orientado a la Intención

Es el mecanismo mediante el cual comunicamos una intención al agente inteligente, proporcionando:

- Propósito.
- Contexto.
- Fundamentos.
- Restricciones.
- Resultados esperados.

Su objetivo es transmitir lo que queremos conseguir, por qué lo queremos y bajo qué condiciones, dejando libertad para determinar el procedimiento técnico.

## DOI — Delegación Orientada a la Intención

Es el principio mediante el cual se delegan objetivos y responsabilidades preservando la intención original y otorgando autonomía para resolverlos.

Quien recibe la delegación puede decidir cómo alcanzar el objetivo dentro del ámbito de autoridad que le ha sido concedido.

La autonomía técnica no implica autonomía para redefinir unilateralmente el propósito ni ampliar la autoridad recibida.

## ACA — Arquitectura de Capacidades Adaptativas

Es una arquitectura basada en capacidades independientes, agnósticas de tecnología, componibles, reutilizables, evolutivas y sustituibles.

Cada capacidad debe cumplir un propósito definido y poder evolucionar tecnológicamente sin comprometer innecesariamente el funcionamiento del sistema completo.

Sus fundamentos incluyen:

- Independencia tecnológica.
- Separación de responsabilidades.
- Contratos e interfaces bien definidos.
- Composición de capacidades.
- Reutilización de componentes existentes.
- Sustitución de implementaciones.
- Evolución independiente.
- Reversibilidad cuando corresponda.

ACA permite aprovechar componentes de terceros, incluso módulos completos, siempre que su incorporación preserve la coherencia, autonomía y evolución del sistema.

La independencia tecnológica debe aplicarse con criterio de ingeniería, evitando abstracciones y complejidad innecesarias.

## Relación entre los cuatro conceptos

- **II** establece la filosofía general.
- **POI** comunica la intención.
- **DOI** permite delegar su realización con autonomía.
- **ACA** proporciona una arquitectura capaz de materializarla y evolucionar en el tiempo.

> **Principio rector:** nosotros dirigimos el propósito; el constructor resuelve la ingeniería; la evidencia demuestra el resultado.

## Aplicación a RoyoFind

- Los Issues y encargos a `pi-engineering-team` siguen el formato POI: propósito, contexto, fundamentos, restricciones y criterios de aceptación verificables, sin fijar procedimiento técnico salvo que una invariante lo exija.
- La autonomía del constructor (DOI) se limita al ámbito delegado por el Issue y por [`AGENTS.md`](../AGENTS.md); cualquier cambio de propósito, de invariante o de autoridad se consulta al propietario.
- Cada capacidad del horizonte ([`VISION.md`](VISION.md)) se diseña bajo ACA: contrato estrecho, dependencia mínima, activación/desactivación independiente, sustituibilidad y reversibilidad.
- La reutilización directa de componentes de WinRust y de terceros se evalúa por calidad, licencia y acoplamiento, no por autoría, y se documenta en [`REUTILIZACION.md`](REUTILIZACION.md).
