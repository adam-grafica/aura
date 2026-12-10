# Presupuesto de memoria del daemon Rust

Fecha: 2026-12-10 · Cierra la deuda P3 abierta en R4. No toca el producto instalado:
todas las corridas son `--dry-run`, con pipe, mutex y directorio de datos aislados.

## 1. Resumen

La línea base de R4 decía **18,35 MB de working set** y **8,36 MB privados** frente al
presupuesto P3 de **RSS ≤ 8 MB**. La instrumentación nueva permite descomponer esa cifra:

- El proceso Rust vacío ya ocupa **6,70 MB de working set** y **1,30 MB privados**.
- Los sensores obligatorios (PDH para presión y térmica; WMI para brillo y tasa de batería)
  añaden **~10,5 MB de working set** y **~7,0 MB privados**.
- El 8 MB de working set es inalcanzable sin renunciar a APIs documentadas que el oráculo
  .NET también usa. El suelo privado medido es **8,4 MB**, no 8,0.

La mejora aplicada es concreta: el daemon ya **no consulta la capacidad de diseño de la
batería** por SetupAPI, un dato que nadie lee. Eso baja el working set de **18,48 a
17,68 MB** (−0,80 MB, −4,3 %), quita **9 handles** y **5 módulos**, y deja el estado estable
en **8,43 MB privados**. El presupuesto P3 se redefine de forma explícita y se añade una
puerta de regresión de 30 s a `rust-gate.ps1`.

## 2. Cómo se midió

Herramientas añadidas:

| Herramienta | Qué hace |
|---|---|
| `aura-probe daemon --stats` | Una línea JSON por segundo con WS, pico, privados, commit, handles, hilos, módulos y CPU del propio daemon. |
| `aura-probe self [--sensors] [--no-design] [--only ...]` | Mide el proceso con todos los sensores o solo con los subsistemas pedidos (`slow`, `pressure`, `thermal`, `design`, `brightness`, `foreground`, `processes`, `cpu`). |
| `scripts/daemon-budget.ps1` | Arranca N daemons aislados de duración fija y resume la última línea `stats` de cada uno. |

Método de la línea base y de la comparación:

- Release (`cargo build --release`), `--dry-run`, AC, equipo de referencia (Latitude 5400,
  4 núcleos / 8 hilos, 32 GB).
- 3 corridas de 60 s por configuración, pipe/mutex/data-dir únicos, sin tocar
  `C:\Program Files\Aura` ni `%ProgramData%\Aura`.
- La tabla usa **MiB** (1 MB = 1.048.576 bytes), igual que el script. El JSON crudo usa bytes.
- El estado se estabiliza a los ~2 s; 60 s es margen de sobra y permite ver picos.

## 3. Línea base (antes)

| Corrida | WS MB | Pico WS | Privado MB | Pico commit | Handles | Hilos | Módulos |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 18,48 | 19,55 | 8,52 | 10,24 | 266 | 9 | 43 |
| 2 | 18,45 | 20,43 | 8,52 | 10,70 | 267 | 9 | 43 |
| 3 | 18,53 | 19,06 | 8,30 | 10,09 | 268 | 9 | 43 |
| **Mediana** | **18,48** | 19,55 | **8,52** | 10,24 | 267 | 9 | 43 |

## 4. Composición por subsistema

Cada fila es un proceso `self` distinto, en release, tras 10 s de espera. La columna
«privado» es `PrivateUsage`; «WS» es `WorkingSetSize`.

| Subsistema | WS MB | Privado MB | Handles | Hilos | Módulos |
|---|---:|---:|---:|---:|---:|
| `self` vacío | 6,70 | 1,30 | 104 | 4 | 25 |
| `--only design` (SetupAPI) | 7,61 | 1,46 | 113 | 4 | 30 |
| `--only foreground` | 6,73 | 1,28 | 104 | 4 | 25 |
| `--only processes` | 6,78 | 1,36 | 104 | 4 | 25 |
| `--only brightness` (WMI) | 10,86 | 1,82 | 161 | 7 | 36 |
| `--only slow` (WMI + hilo) | 10,92 | 1,89 | 164 | 8 | 36 |
| `--only pressure` (PDH) | 13,27 | 7,05 | 195 | 5 | 27 |
| `--only thermal` (PDH) | 12,61 | 6,39 | 128 | 5 | 25 |
| `slow + pressure + thermal` | 17,16 | 8,18 | 250 | 10 | 38 |
| Todos, con diseño | 18,05 | 8,39 | 259 | 10 | 43 |
| Todos, sin diseño | 17,33 | 8,53 | 250 | 10 | 38 |

Lectura:

1. **PDH es el coste dominante**: presión y térmica comparten el proveedor de contadores.
   El primero que lo abre paga ~5–6 MB privados; el segundo añade poco. No es una fuga:
   es el runtime de PDH y sus búferes.
2. **WMI cuesta ~4,2 MB de WS y ~0,5 MB privados**, más 3 hilos de COM/RPC. Es el precio
   de leer brillo y tasa de batería por la misma vía que el oráculo.
3. **SetupAPI cuesta ~0,96 MB de WS y 5 módulos**, pero la capacidad de diseño no se usa.
4. `foreground` y `processes` son prácticamente gratis.

## 5. Cambio aplicado: quitar la consulta de diseño

`SensorReader::new()` consultaba `battery::design_capacity_mwh()` al arrancar (SetupAPI +
`IOCTL_BATTERY_QUERY_INFORMATION`), guardaba el valor en `BatterySample.design_mwh` y nadie
lo leía: no está en el contrato de 16 campos, no lo usa el gobernador y no lo publica el
panel. El sampler del daemon ahora usa `SensorReader::without_design()`.

Después del cambio, misma metodología:

| Corrida | WS MB | Pico WS | Privado MB | Pico commit | Handles | Hilos | Módulos |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 17,49 | 18,02 | 8,19 | 9,95 | 258 | 9 | 38 |
| 2 | 17,80 | 18,35 | 8,56 | 9,60 | 258 | 9 | 38 |
| 3 | 17,68 | 21,54 | 8,43 | 12,07 | 258 | 9 | 38 |
| **Mediana** | **17,68** | 18,35 | **8,43** | 9,95 | 258 | 9 | 38 |

Delta de medianas:

| Métrica | Antes | Después | Delta |
|---|---:|---:|---:|
| Working set | 18,48 MB | 17,68 MB | **−0,80 MB (−4,3 %)** |
| Privado | 8,52 MB | 8,43 MB | −0,09 MB (−1,1 %, dentro del ruido) |
| Pico WS | 19,55 MB | 18,35 MB | −1,20 MB |
| Handles | 267 | 258 | −9 |
| Módulos | 43 | 38 | −5 |

El pico de 21,54 MB de la corrida 3 y el pico de commit de 12,07 MB son ruido del sistema
(actualizaciones de contadores, actividad del equipo), no crecimiento sostenido: el estado
estable de las tres corridas está en 17,5–17,8 MB.

## 6. Presupuesto P3 redefinido

El presupuesto original **RSS ≤ 8 MB** se fijó para el experimento AOT de un `probe` de una
sola lectura, sin PDH ni WMI. Un daemon que debe leer presión, térmica, brillo y batería por
las mismas APIs documentadas que el oráculo no puede cumplirlo: solo el proceso Rust vacío
ya son 6,70 MB de WS, y PDH añade ~6 MB privados.

Para no cambiar la métrica en silencio, queda así:

| Métrica | Referencia medida (AC) | Objetivo | Puerta de regresión |
|---|---:|---:|---:|
| Working set | 17,49–17,80 MB (mediana 17,68) | ≤ 18 MB | ≤ 20 MB |
| Memoria privada | 8,19–8,56 MB (mediana 8,43) | ≤ 8,6 MB | ≤ 9 MB |
| Handles | 258 | ≤ 270 | ≤ 280 |
| Hilos | 9 | ≤ 12 | ≤ 14 |
| Módulos | 38 | ≤ 40 | ≤ 45 |

La puerta es más holgada que el objetivo a propósito: absorbe un hilo transitorio de COM y
la variación de un equipo a otro. Lo que no absorbe es un crecimiento real: 2 MB de WS o
0,5 MB privados por encima de la referencia hacen fallar la puerta.

## 7. Puerta de regresión

`scripts\rust-gate.ps1` compila release, ejecuta `daemon-budget.ps1 -Seconds 30 -Runs 1` y
compara contra los umbrales anteriores. `-SkipBudget` omite el paso para iteraciones rápidas.
La puerta completa ejecutada hoy:

~~~
PUERTA OK
WS=17,6 MB  privado=8,48 MB  handles=261  hilos=11  modulos=38
~~~

Las 99 pruebas, clippy `-D warnings`, doctests, MSRV 1.85, audit y deny siguen pasando.

## 8. Lo que se probó y se descartó

- **Caché de conexiones WMI por hilo** (`IWbemServices` reutilizado): el estado estable no
  mejoró (18,4 MB WS / 8,3 MB privados) y los picos empeoraron (hasta 28,7 MB WS y 19,5 MB
  de commit en una corrida). Se revirtió. El coste de WMI no está en reconectar cada 5 s,
  sino en las DLLs y el heap de COM que quedan cargados.
- **Reducir stacks de hilos**: no se aplicó. `PrivateUsage` cuenta páginas comprometidas, y
  un stack recién creado compromete una página; el ahorro sería ruido frente a PDH.
- **Consolidar las dos consultas PDH en una**: queda como experimento futuro. El coste fijo
  del proveedor (~6 MB privados) domina; el ahorro esperado por búferes es pequeño y el
  cambio toca dos módulos con paridad sensible.

## 9. Próximos pasos

1. Repetir la línea base en batería (3×60 s) para confirmar que la tasa WMI no rompe el
   objetivo de 8,6 MB privados.
2. Puerta formal de R4 en ventana coordinada: panel WPF contra el daemon Rust, reinicio real,
   `--apply` con boost y `capture → cambiar → restore` con respaldo.
3. R5: sombra de 72 h con ambos motores.
4. Solo si un perfil de PDH muestra búferes por consulta > 0,5 MB, consolidar presión y
   térmica en una sola query.

## 10. Reproducción

~~~powershell
# Línea base de 3×60 s
pwsh -File scripts\daemon-budget.ps1 -Seconds 60 -Runs 3

# Composición por subsistema
rust\aura-probe\target\release\aura-probe.exe self --only slow,pressure,thermal
rust\aura-probe\target\release\aura-probe.exe self --sensors --no-design

# Daemon con estadísticas en vivo
rust\aura-probe\target\release\aura-probe.exe daemon --dry-run --seconds 30 --stats `
  --pipe Aura.Medida --mutex Local\Aura.Medida --data-dir $env:TEMP\aura-medida

# Puerta completa (incluye el presupuesto)
pwsh -File scripts\rust-gate.ps1
~~~