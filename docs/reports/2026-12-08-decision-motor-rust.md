# Decisión del motor: Rust, NativeAOT o .NET actual (medido)

**Fecha:** 2026-12-08 · **Máquina:** Dell Latitude 5400 · i5-8265U (4C/8T) · **32 GB** RAM · Windows 11 26220 x64
**Método:** mismo protocolo en los tres candidatos, 20 procesos nuevos por medida, RSS pico del SO (`PROCESS_MEMORY_COUNTERS_EX`), y **suelo del arnés medido** con `cmd.exe /c exit` intercalado.

## 1. Resultados

| Métrica | .NET JIT (actual) | NativeAOT | Rust (`aura-probe`) |
|---|---:|---:|---:|
| Tamaño del ejecutable | 65,2 MB | 8,8 MB | **172 KB** |
| RSS pico `status` | 43,3 MB | 18,6 MB | **7,3 MB** (7,8 pico) |
| Arranque en frío p50 | 146,9 ms | 96,0 ms | **73,7 ms** |
| Suelo del arnés ese día | 66,3 ms | 66,3 ms | 58,3 ms |
| **Coste sobre el suelo** | +80,6 ms | +29,7 ms | **+15,4 ms** |
| Lectura de sensores p50 / p95 | 17,1 / **224,3 ms** | 2,4 / 8,1 ms | 5,9 / 6,9 ms |
| Decisión p50 / p95 | 42 µs / **1.390 µs** | **11 µs / 27 µs** | no implementada |
| CPU de `status` | 1.156 ms | 406 ms | ~16 ms |

Fuentes: `docs/reports/2026-12-08-aot-experiment.md`, `docs/reports/2026-12-08-rust-probe.md`, `docs/reports/2026-12-08-corpus-paridad.md`. Las cifras son pico de proceso, no media: es el peor caso que ve el usuario.

## 2. Tres correcciones que me obligo a asumir

1. **El presupuesto de "arranque ≤ 30 ms" estaba mal escrito.** Un `cmd.exe /c exit` tarda 58–66 ms en este equipo con este arnés. Ningún proceso puede arrancar en 30 ms de pared. La métrica honesta es **coste por encima del suelo**: Rust +15 ms, AOT +30 ms, JIT +81 ms.
2. **Este equipo tiene 32 GB, no 16 GB.** El dato anterior del proyecto era erróneo. Cambia la lectura de "cuánta RAM importa": 36 MB ahorrados no salvan una sesión con 32 GB, así que la RAM **no** es el argumento principal.
3. **AOT no es una opción real hoy.** Rompe la persistencia JSON (serialización por reflexión deshabilitada) y WMI/COM (brillo, térmica, tasa de batería). Con el código actual, el daemon AOT **no arrancaría**, porque `snapshot.json` se deserializa sin protección.

## 3. Lo que el lenguaje sí cambia y lo que no

Lo que **no** cambia: la fluidez. Las palancas son las mismas APIs (prioridad, EcoQoS, modo background, plan de energía). El activo medido —p95 35 → 7 ms, −2,65 W, espera 2,66 %— viene del gobernador, no del compilador.

Lo que **sí** cambia, medido:

- **Tamaño:** 65,2 MB → 172 KB. El ZIP pasa de ~150 MB a ~4 MB con el panel, y desaparece la extracción a temp del primer arranque (p95 3,17 s en JIT).
- **Arranque:** el `ensure` cada 10 min pasa de +81 ms a +15 ms sobre el suelo; 144 veces al día son ~19 s de CPU menos, que es poco, pero deja de tener coste visible en un portátil.
- **Cola del bucle:** el tick del daemon .NET tiene **p95 de 224 ms** por WMI; en nativo es de 6,9 ms. No congela la interfaz del usuario (proceso aparte), pero sí retrasa la reacción de Aura ante un pico de presión o un cambio de foco hasta un cuarto de segundo.
- **Memoria:** 43,3 → 7,3 MB. Real, pero con 32 GB es higiene, no milagro.

Conclusión honesta: **Rust gana el contrato de footprint y de latencia interna con argumentos, no por moda.** No hace que Windows sea más rápido.

## 4. Decisión

- **D1.** El motor de la versión 1.0 se reescribe en **Rust** (MSVC, un binario, sin runtime), con el .NET actual como **oráculo** hasta que la paridad esté demostrada.
- **D2.** El .NET **no se tira**: se queda instalado como `Aura\legacy\Aura.exe` y es la vuelta atrás automática si el binario nuevo falla tres veces en 24 h.
- **D3.** El **panel WPF se queda** durante la transición: habla el mismo pipe `Aura.Agent.v1` y el mismo `AuraStatus`. Portarlo es estética, no fluidez; va al final y solo si el daemon cumple sus números.
- **D4.** Arquitectura obligatoria del motor nuevo: **hilo de muestreo** (2 s, PDH/ETW, nunca Toolhelp en el camino caliente) + **decisión sobre estado cacheado**, para que decidir cueste decenas de µs y no milisegundos. Toolhelp costó 5,58 ms de los 5,94 ms de lectura: 94 % del coste.
- **D5.** El formato `snapshot.json` y el contrato del pipe se **conservan campo por campo**. Si Rust no puede restaurar el snapshot del .NET, la desinstalación deja el equipo con el plan de Aura puesto: inaceptable.

## 5. Puertas para cambiar el testigo (ninguna se negocia)

| Puerta | Criterio | Evidencia |
|---|---|---|
| **P1 Paridad** | 100 % de decisiones y 14/14 campos sobre el corpus congelado, en AC y en DC | `aura corpus --from … --verify` con el binario Rust |
| **P2 Sombra** | 72 h leyendo los mismos sensores, 0 divergencias de decisión | registro comparado de ambos daemons |
| **P3 Presupuesto** | RSS ≤ 8 MB · arranque ≤ +30 ms sobre el suelo · decisión p95 ≤ 50 µs · muestreo ≤ 0,4 % de un núcleo | medidas con el mismo arnés de este informe |
| **P4 Reversión** | 3 salidas anómalas en 24 h → vuelve a `legacy` sola y lo registra | prueba provocada con un binario que aborta |
| **P5 Actuadores** | prioridad, EcoQoS, background, brillo y plan validados en sesión controlada, `aura rollback` en < 1 min | sesión grabada |

## 6. Corpus de paridad (ya congelado)

- 600 muestras a 1 Hz, 14 campos por muestra: **8.400 comparaciones, 0 desaciertos**.
- SHA-256 `a5dee73b50123e7b3aefd595d3fd844fb984f7d8d32f28ad641ef2e178d842ae` (529.458 B).
- Contiene un episodio real de presión (cola 38, CPU 100 %) y 103 ticks con boost apagado por inactividad.
- Coste de grabar: 11,7 ms de CPU por muestra (1,17 % de un núcleo, 0,146 % del equipo); de eso, **0,052 ms es decidir** y 6,7 ms es leer el sistema. El objetivo de F2 es bajar la lectura, no la decisión.

## 7. Calendario y riesgo

| Fase | Contenido | Estimación |
|---|---|---|
| R0 | Corpus y arnés de paridad | **hecho** |
| R1 | Sensores nativos (batería, brillo, térmica, PDH, procesos, foco) | 2 días |
| R2 | Gobernador con paridad 100 % sobre el corpus | 3 días |
| R3 | Actuadores, IPC v1, tarea, registro, desinstalación | 4 días |
| R4 | Sombra 72 h en este equipo | 3 días (en paralelo) |
| R5 | Cambio de testigo, soak y legacy como respaldo | 3 días |

Riesgo principal: reimplementar en Rust un detalle que el .NET resolvía por COM (WMI de brillo/térmica). Mitigación: brillo por WMI, PDH para térmica y presión, y batería por IOCTL + WMI, validados en `aura-probe` con paridad medida (`2026-12-08-r1-sensores-rust.md`). La vía prevista para el brillo, Dxva2, **no funciona** en este panel eDP: encuentra el monitor pero `GetMonitorBrightness` devuelve FALSE. Riesgo segundo: divergencia de decisión por diferencias de redondeo; mitigación: los campos numéricos se comparan con tolerancia declarada en el verificador, no con igualdad de bits.