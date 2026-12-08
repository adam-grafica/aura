# Aura — migración total a Rust: alcance, orden y puertas

Fecha: 2026-12-08 · Decisión del constructor: el producto final es **100 % Rust**.
Estado: R1 cerrada, R2 en construcción. Este documento fija qué significa "100 %" y qué se
mide antes de dar cada paso. No sustituye a `2026-12-08-decision-motor-rust.md`: lo extiende
del motor al producto completo.

## Qué significa 100 % Rust

En el equipo del usuario no queda runtime .NET, ni WPF, ni WebView2, ni reflexión:

| Pieza | Hoy | Destino |
|---|---|---|
| Sensores | Rust (R1, cerrado) | igual |
| Decisión | Rust (R2, en curso) | igual |
| Actuadores | .NET | Rust (`powrprof`, `SetProcessInformation`, WMI, `SetPriorityClass`) |
| Daemon, IPC, tareas | .NET | Rust (`windows`: pipes, mutex, COM del Programador de tareas) |
| Persistencia y diario | .NET | Rust (JSON a mano, rotación) |
| CLI | .NET (`Aura.Cli`) | Rust (`aura`) |
| Panel | WPF (155 MB) | Rust, framework a decidir por medición |
| Instalador | `aura install` .NET + ZIP | `aura install` Rust + ZIP; MSI/MSIX solo si hace falta |
| Oráculo de paridad | .NET | .NET hasta R5; después `legacy/`, sin ejecutarse en el equipo |

Lo que **no** cambia: protocolo del pipe v1, esquema JSON de sensores y decisión, corpus de
paridad, reversibilidad de todo actuador, lista blanca dura de Traycer, cero telemetría.

## Por qué

No es por moda. Es por superficie: un solo toolchain, sin runtime que instalar, sin reflexión que
rompa al recortar, sin dos modelos de memoria. El ZIP actual pesa 94,4 MB y arrastra 65 MB de
daemon y 155 MB de panel; el oráculo Rust pesa 223 KB. El objetivo medible es un paquete de
**≤ 15 MB** con daemon y panel incluidos, y un RSS de daemon **≤ 8 MB** (ya es puerta P3).

## Orden y puertas

| Paso | Contenido | Puerta para pasar |
|---|---|---|
| R2 | Decisión sobre estado cacheado + hilo de muestreo 2 s | `replay` con **0 desaciertos en los 14 campos** sobre las 600 muestras |
| R3 | Actuadores: plan, overlay, brillo, EcoQoS, prioridad, hibernación | cada actuador aplica, revierte y se mide; snapshot restaurado al 100 % |
| R4 | Daemon nativo: pipe v1, mutex, latido, tareas | el panel WPF actual funciona contra el daemon Rust sin cambios; reinicio real probado |
| R5 | Sombra 72 h con ambos motores | cero divergencias de decisión; si hay 3 fallos en 24 h, se revierte solo |
| R6 | Panel Rust | prototipo de 3 pantallas medido: RSS ≤ 40 MB, arranque ≤ 300 ms, bandeja y accesibilidad |
| R7 | Instalador Rust y paquete final | instalar, reiniciar y desinstalar en una VM limpia sin dejar rastro |
| R8 | Retirar .NET a `legacy/` | el producto funciona sin .NET instalado |

## Panel: candidatos y criterio

No se elige por gusto; se elige con un prototipo de tres pantallas (estado, batería/consumo,
fluidez) y estas medidas:

1. **egui/eframe** — Rust puro, inmediato, sin WebView. Riesgo: aspecto propio (no nativo) y
   accesibilidad limitada.
2. **Win32 nativo con `windows`** — Rust puro, cero dependencias nuevas, aspecto del sistema.
   Riesgo: más código para bandeja, DPI y temas.
3. **Slint** — declarativo y pequeño. Riesgo: licencia (royalty-free con condiciones) y que
   añade un compilador propio al flujo.

Descartado de entrada: **Tauri** (WebView2 no es 100 % Rust y añade una dependencia del sistema)
y **WPF** (es justo lo que se retira).

## Riesgos que se aceptan con los ojos abiertos

- **GUI en Rust menos madura que WPF.** Se mitiga midiendo el prototipo antes de comprometerse.
- **Accesibilidad.** egui no ofrece UIA completo; si el prototipo no pasa una revisión básica de
  teclado y lector de pantalla, se elige Win32 nativo.
- **Programador de tareas por COM.** Ya está resuelto en .NET; en Rust es más código, pero la
  interfaz está documentada. Alternativa medida: servicio de Windows (descartado por ahora:
  requiere más privilegios y complica la desinstalación).
- **Un solo equipo.** La migración total no cambia el hecho de que la validación es local; R7
  exige una VM limpia y, cuando sea posible, un segundo equipo.
- **Firma de código.** Sigue siendo el gasto más rentable antes de publicar.

## Lo que no se promete

- No se promete un tamaño exacto del panel hasta medirlo.
- No se promete que el panel Rust quede idéntico al WPF: será una decisión de diseño explícita.
- No se declara "100 % Rust" hasta que R8 esté cerrado y verificado sin .NET instalado.