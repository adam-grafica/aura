# R6 — prototipo del panel nativo

Fecha: 2026-12-10. Primer paso de R6: decidir la tecnología del panel con una medición,
no con una preferencia. No toca el producto instalado ni el daemon.

## 1. Qué se midió

Un binario Win32 nativo mínimo, en release, con:

- ventana propia y tipografía Segoe UI;
- icono y menú en la bandeja (`Shell_NotifyIconW`);
- DPI por monitor (`DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`);
- auto-medición: escribe `ready` con los milisegundos hasta el primer pintado y un `tick`
  por segundo con `WorkingSetSize`, memoria privada, handles, hilos y módulos.

No habla todavía con el daemon: el objetivo era medir la tecnología, no enseñar una maqueta.
Código: `rust/aura-panel-proto/`. Reproducción al final.

## 2. Cifras

Dos corridas, ventana visible, equipo de referencia en AC:

| Corrida | Arranque | WS estable | Pico WS | Privado | Handles | Hilos | Módulos |
|---|---:|---:|---:|---:|---:|---:|---:|
| `--seconds 5` | **119,4 ms** | **16,45 MiB** | 16,94 MiB | 2,30 MiB | 215 | 5 | 37 |
| `--seconds 3` | **78,0 ms** | **15,71 MiB** | 16,21 MiB | 2,25 MiB | 205 | 5 | 36 |

El estado se estabiliza en el primer segundo. El binario pesa **166 KB**.

La CPU del prototipo no es representativa: cada `tick` llama a `self_proc::read()`, que abre
un snapshot de ToolHelp para contar módulos e hilos (~40–47 ms por segundo, ~4 % de un
núcleo). El panel real no se introspecciona; solo pinta cuando cambia el estado.

## 3. Contraste con la puerta R6

| Requisito | Presupuesto | Medido | Veredicto |
|---|---:|---:|---|
| Memoria (RSS) | ≤ 40 MB | 16,45 MiB | **41 % del presupuesto** |
| Arranque | ≤ 300 ms | 119 ms | **40 % del presupuesto** |
| Bandeja | sí | sí | cumplido |
| DPI | por monitor | v2 declarado | falta probar 125/150/200 % |
| Teclado | básico | no implementado | pendiente |
| Accesibilidad | básica | no implementada | pendiente |

## 4. Decisión: Win32 nativo

Se elige **Win32 nativo** para el panel de R6:

1. Cumple la puerta con margen amplio (41 % de RSS y 40 % de arranque).
2. No añade dependencias: el crate `windows` ya está en el proyecto y el binario es de 166 KB.
3. Bandeja, DPI y menús son APIs nativas; no hay capa intermedia que medir ni actualizar.
4. egui/eframe y Slint añaden dependencias, binario y RAM. No se midieron porque la opción
   nativa ya cumple; se descartan por coste, no por opinión. Si en el futuro una pantalla
   necesita gráficos complejos, se revisa con una medición nueva.

El riesgo aceptado es más código de UI y accesibilidad manual (UIA/MSAA). Se mitiga con
módulos pequeños, `InvalidateRect` solo cuando cambie el estado y pruebas de humo por pantalla.

## 5. Lo que falta para el panel completo

1. Cliente del pipe v1 (`Aura.Agent.v1`) y modelo de los 22 campos.
2. Tres pantallas: estado, batería/consumo y fluidez.
3. Bandeja con menú de modo (Auto/Performance/Eco/Pause), abrir y salir; doble clic.
4. DPI 100/125/150/200 %, teclado (Tab/Enter/Esc) y nombres UIA.
5. Arranque sin bloquear el primer pintado: el estado se pinta primero y el pipe se consulta
   después, con reconexión si el daemon no está.
6. Medición final del panel completo contra la misma puerta.

## 6. Limitaciones del prototipo

- El cierre automático no es fiable: `DestroyWindow` desde `WM_TIMER` no siempre termina el
  bucle y el `exit` no se escribe. El panel real usará un hilo de control o `WM_CLOSE`
  explícito; no se hereda este código de cierre.
- El prototipo no tiene teclado ni accesibilidad; la puerta R6 no se declara cerrada con él.
- La CPU medida incluye la introspección, no la UI.

## 7. Reproducción

~~~powershell
cd rust\aura-panel-proto
cargo build --release
.\target\release\aura-panel-proto.exe --seconds 5 --out "$env:TEMP\aura-panel.json"
Get-Content "$env:TEMP\aura-panel.json"
~~~

Cada línea es un evento JSON: `ready` con `ms` y `proc`, `tick` con `t` y `proc`.