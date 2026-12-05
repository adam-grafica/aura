# Aura W3 — Modo AC ultrafluido: la palanca de prioridad

Fecha: 2026-12-05 · Equipo: Dell Latitude 5400 · i5-8265U (4C/8T) · Windows 11 · enchufado

## Qué se construyó

| Pieza | Archivo | Qué hace |
|---|---|---|
| Banco de latencia | `src/Aura.Core/Bench/LatencyBench.cs` + `aura bench latency` | Mide la latencia de planificación del primer plano bajo carga, alternando su prioridad. Puerta de arranque de procesos incluida. |
| Prioridad del primer plano | `src/Aura.Core/Actuators/ForegroundBoostActuator.cs` | Sube a `AboveNormal` (o `High`) el proceso con el foco y restaura su clase original al cambiar de ventana. |
| Decisión en el gobernador | `src/Aura.Core/Governor/Governor.cs` | Solo en AC, con el usuario delante, en modo Auto o Performance. En batería, pausa o inactividad se suelta. |
| Configuración | `AuraConfig.ForegroundBoost` | `"above"` (por defecto), `"high"` u `"off"`. |

## Cómo se midió

`aura bench latency --workers 16 --seconds 20 --starts 5` (y `--priority above` para la segunda corrida).

- 16 procesos de carga con el mismo ciclo de trabajo que el banco de fluidez; carga real 7,3–7,4 núcleos de 8.
- Cuatro ventanas alternas: normal · elevada · normal · elevada. Así la deriva térmica se cancela.
- La sonda es un `Sleep(10)` cronometrado con resolución de 1 ms: mide cuánto tarda Windows en devolver el turno. **No mide el compositor ni el input real**; se llama por su nombre.
- Puerta de arranque: 5 lanzamientos del propio ejecutable con el comando `version`, sin carga. Mediana 131 ms, peor 159 ms (5/5). Sirve para detectar regresiones entre corridas; no es el arranque de Chrome.

## Resultados

### Prioridad `High`

| Fase | p50 | p95 | p99 | Tirones | Cola | Carga |
|---|---|---|---|---|---|---|
| normal | 1,5 ms | 7,2 ms | 11,7 ms | 0,0 % | 40,6 | 6,4 |
| alta | 0,6 ms | **1,6 ms** | 2,1 ms | 0,0 % | 35,0 | 6,8 |
| normal | 4,5 ms | 15,3 ms | 21,2 ms | 0,2 % | 30,8 | 7,3 |
| alta | 0,6 ms | **1,6 ms** | 2,1 ms | 0,0 % | 27,2 | 7,1 |

Mejora del p95: **+83,6 %** (2 parejas). Carga del fondo: +0,10 núcleos (sin hambre).

### Prioridad `AboveNormal`

| Fase | p50 | p95 | p99 | Tirones | Cola | Carga |
|---|---|---|---|---|---|---|
| normal | 9,8 ms | 20,0 ms | 20,8 ms | 0,3 % | 25,2 | 7,4 |
| sobre-normal | 1,1 ms | **2,1 ms** | 2,6 ms | 0,0 % | 33,4 | 7,3 |
| normal | 10,0 ms | 18,7 ms | 20,5 ms | 0,2 % | 28,4 | 7,3 |
| sobre-normal | 1,1 ms | **2,1 ms** | 2,7 ms | 0,0 % | 35,8 | 7,3 |

Mejora del p95: **+89,0 %**. Carga del fondo: −0,05 núcleos.

## Decisión

Se adopta **`AboveNormal`**, no `High`. Da la misma mejora (p95 2,1 ms frente a 1,6 ms) con menos capacidad de adelantar al audio y a las herramientas del usuario. `High` sigue disponible en `config.json` para quien lo quiera.

Salvaguardas implementadas:

- Nunca se toca el núcleo del sistema, el audio (`audiodg`) ni la seguridad (Defender, Security Health). Lista dura, con pruebas.
- Nunca se baja la prioridad de un proceso que ya venía por encima del objetivo.
- Al cambiar de ventana se restaura la anterior antes de elevar la nueva: no se acumulan elevaciones.
- En batería, pausa o con el usuario inactivo se suelta. Al morir el daemon se restaura, porque la clase de prioridad sobreviviría a su muerte.
- Un test de integración eleva un proceso real, comprueba `High` y verifica que vuelve a `Normal`.

## Límites honestos

- La sonda mide el turno de CPU de **su propio proceso**; una app real también paga compositor, GPU y entrada. La mejora en la sensación será menor que el 83–89 % medido.
- El fondo no perdió rendimiento porque la sonda no calcula; una app de primer plano que sí compute a `AboveNormal` sí tomará más CPU que el fondo. Es el precio de la palanca, y no se ha medido en un uso real todavía.
- **Pendiente: 10 min de carga con la térmica registrada.** No se ejecutó para no encender el ventilador a tope de madrugada sin nadie delante. El diario del daemon ya escribe el motivo ACPI cuando cambia; basta con mirar que no aparezca `0x01`/`0x08`.
- **Pendiente: build ≥5 % más rápido.** Requiere instalar el build nuevo (UAC) y medir `dotnet build` con Aura delante.
- No se ha implementado la guarda de fluidez en AC como palanca separada: se evalúa en su propia corrida para no mezclar dos cambios.