# Aura 1.0 — Diseño del producto

- **Fecha:** 2026-12-07
- **Estado:** aprobado el enfoque (opción 3 sobre 2, ZIP portable + `install`, fases F0–F4). Pendiente de revisión del constructor.
- **Alcance:** convertir Aura de agente medido en un portátil concreto a producto instalable en cualquier Windows 11 x64, con detección de hardware y auto-afinación sin LLM en el motor.

## 1. Intención

Aura existe para que un Windows normal se comporte como un Mac: el primer plano responde al instante, el fondo no compite, la espera es disciplinada y la energía se gasta según la demanda. Hoy está medido y afinado en un Dell Latitude 5400 (i5-8265U, 4C/8T, 50,99 Wh). El producto tiene que hacer lo mismo en un equipo que nunca ha visto, sin que el usuario toque nada, y demostrar con números que mejoró.

La diferencia con el resto de "optimizadores" es la misma que ya sostiene el proyecto: **nada se aplica si no se mide**. Aura no limpia registros ni desactiva servicios; ajusta palancas documentadas y verifica el resultado con un banco antes y después.

## 2. Objetivos

1. Instalarse y funcionar en cualquier Windows 11 x64 (y Windows 10 1809+ como mejor esfuerzo, declarado "sin probar").
2. Detectar el hardware y elegir un perfil sin intervención: sobremesa, portátil o portátil de muchos núcleos.
3. Derivar los umbrales del hardware, no de constantes pensadas para un i5 de 4 núcleos.
4. Auto-afinar: leer telemetría real, proponer cambios y validarlos con un A/B en el propio equipo antes de aplicarlos; revertir si hay regresión.
5. Ser fiable: si el daemon se cuelga, algo lo levanta y queda registrado.
6. Distribuirse gratis como ZIP portable con `install`/`uninstall` verificados, y un botón de donación.
7. Mantener el coste en reposo por debajo del 1 % de CPU y 60 MB de RAM.

## 3. No-objetivos

- No habrá LLM en el motor durante la 1.0. La clave compatible con OpenAI queda para la 1.1, opcional, apagada por defecto y leyendo solo informes exportados.
- No se soporta ARM64 en la 1.0.
- No se toca la red (TCP autotuning, "optimizadores" de DNS) ni se promete más ancho de banda. Lo medible es que la red y el vídeo no se degraden bajo carga.
- No se desactivan servicios, VBS, Defender ni actualizaciones.
- No hay telemetría ni llamadas de red por defecto.
- No se soporta multiusuario, cambio rápido de sesión ni RDP. La 1.0 asume **un usuario, administrador local, que instala y usa el equipo**; se declara en el README.

## 4. Anti-objetivos

Si el producto acaba siendo cualquiera de estas cosas, el diseño falló aunque compile:

- Un limpiador de registro con otro nombre.
- Una lista de tweaks sin forma de saber si ayudan.
- Un programa que promete "Internet más rápido" sin una medición que lo respalde.
- Un agente que se cuelga en silencio y deja al usuario creyendo que está activo.
- Un instalador que pide admin para todo y asusta en el primer arranque.

## 5. Restricciones

- Windows 11 x64 como objetivo; .NET 8 self-contained, single-file (ya se publica así).
- Aplicar energía (overlay/EPP, plan, standby) requiere elevación; el panel no.
- Un solo proceso elevado por sesión, sin servicio en Session 0 (decisión vigente).
- El pipe `Aura.Agent.v1` atiende un cliente a la vez; el panel es el único cliente previsto.
- La tarea programada `Aura Agent` se controla sin UAC; instalarla sí lo requiere.
- El usuario trabaja con agentes de IA en segundo plano: las mediciones largas no pueden depender de que deje el equipo quieto.
- Instalación y uso por el mismo usuario, administrador local: el daemon necesita ver el primer plano de la sesión que se usa. Un usuario estándar exigiría un helper por sesión y queda fuera de la 1.0.
- Datos en `%ProgramData%\Aura`; el modo portable usará una carpeta junto al ejecutable.

## 6. Enfoques considerados

| Enfoque | Qué hace | Por qué no |
|---|---|---|
| 1. Tabla de perfiles | Detecta hardware y elige un perfil prehecho | Es lo que hace todo el mundo; nunca supera a la tabla y no se diferencia |
| 2. Perfil por fórmula | Deriva umbrales de núcleos, batería y capacidades | Instantáneo y explicable, pero no sabe si acierta |
| **3. Bucle con banco** | Fórmula como punto de partida; AuraLab propone; el banco valida en ese equipo | **Elegido.** Es el único que puede afirmar "mejoró en tu máquina" sin haberla visto |

La 2 no se descarta: es el estado inicial de la 3.

## 7. Arquitectura

### 7.1 Capa de detección (proyecto `Aura.Hardware`)

Lee una vez al arrancar y cada 6 h, y guarda `hardware.json` junto a la configuración.

| Dato | Fuente | Si falta |
|---|---|---|
| CPU: nombre, núcleos físicos/lógicos, MHz | `Win32_Processor` | Perfil conservador de 2C/4T |
| RAM | `Win32_ComputerSystem` | 8 GB asumidos |
| Batería: presencia, diseño, carga completa, salud | `Win32_Battery` + `BatteryStatus` WMI | Se desactiva toda la lógica de batería |
| Chasis (portátil/sobremesa) | `Win32_SystemEnclosure.ChassisTypes` | Se infiere de la batería |
| Brillo controlable | `WmiMonitorBrightness` | No se toca el brillo |
| Disco (SSD/HDD) | `MSFT_PhysicalDisk.MediaType` | Sin efecto en 1.0; se registra |
| Zona térmica | PDH `\\Thermal Zone Information(*)\\Throttle Reasons` | "Temperatura no disponible" (ya ocurre hoy) |
| Hibernación disponible | `powercfg /a` | No se hiberna |
| Overlay/EPP soportado | `PowerSetActiveOverlayScheme` | Solo plan de energía clásico |
| EcoQoS soportado | `ProcessPowerThrottling` | Se omite la domesticación por EcoQoS |
| Build de Windows | `Environment.OSVersion` | Se registra y se aplica la matriz de capacidades |

Salida: un `HardwareProfile` inmutable que el resto del sistema consulta. Nada de detección dispersa por el código.

### 7.2 Perfil y umbrales derivados

Con `N` = procesadores lógicos:

- `PressureElevatedQueueLength = max(2, N/2)` — con 8 hilos da 4, el valor medido hoy.
- `PressureCriticalQueueLength = max(4, N)` — con 8 hilos da 8.
- `DemandEnterTotalCpuPercent = 50`, `DemandEnterForegroundCpuPercent = 20` (proporcionales a la capacidad; AuraLab puede moverlos).
- DPC 5 % / 12 % se mantienen: es tiempo absoluto, no relativo a núcleos.
- `AcBrightness`/`DcBrightness` solo si hay control de brillo; en sobremesa, sin efecto.
- Hibernación en espera solo si hay batería y `powercfg /a` la ofrece.
- En sobremesa: sin lógica de batería, sin brillo, sin hibernación; el foco es latencia y fluidez.

Perfiles:

| Perfil | Condición | Cambios |
|---|---|---|
| Sobremesa | Sin batería o chasis de escritorio | Sin batería/brillo/hibernación; overlay Performance fijo en AC |
| Portátil | Batería y `N ≤ 8` | Comportamiento actual medido |
| Portátil de muchos núcleos | Batería y `N ≥ 12` | Umbrales de cola más altos, EPP menos agresivo, más margen al fondo |
| Desconocido | Detección incompleta | Solo overlay + fluidez; se registra por qué |

El perfil y los umbrales efectivos se muestran en `aura status` y en el panel, con la razón ("derivado: 8 hilos → cola 4/8").

### 7.3 AuraLab (auto-afinación)

Sin LLM: reglas explícitas, percentiles y A/B. Cuatro piezas y tres reglas de convivencia.

**Dónde vive.** AuraLab es una librería dentro del daemon, no un proceso aparte: es el único que ya lee sensores, sabe si el usuario está inactivo y puede abortar. El daemon programa las validaciones, las ejecuta reutilizando el código del banco y aplica el resultado. Los comandos `aura lab` del CLI pasan por el pipe existente y solo consultan o fuerzan.

**Configuración en caliente.** `config.json` se relee en cada reconciliación (60 s) comparando fecha de modificación, sin reiniciar el daemon. Un cambio adoptado entra en vigor en ≤ 60 s y queda en el log con el valor anterior.

**Precedencia.** `efectivo = derivado del hardware → adopciones del laboratorio → config.json del usuario`. Cada clave recuerda su origen (`derived`, `lab`, `config`). Lo que el usuario escribe a mano gana siempre y el laboratorio no lo pisa. Una re-detección invalida solo las claves `derived`/`lab` que dependan del perfil, y lo registra.

**a) Telemetría estructurada.** Dos flujos en `%ProgramData%\Aura\telemetry\`:

- *Muestras* cada 60 s: cola, DPC, CPU total y del primer plano, nivel de presión, modo, overlay, brillo, vatios si hay batería, perfil activo.
- *Eventos* de transición: entrada y salida de presión con su duración, cambio de modo, de overlay, de brillo y de perfil.

Sin nombres de procesos ni rutas. Unos 300 KB/día; rotación a 30 días. La latencia no se mide en pasivo: sale de los bancos, porque una sonda periódica costaría más energía de la que ahorra.

**b) Motor de propuestas.** Reglas con disparador explícito. Ejemplos reales:

- *p95 de cola en calma por encima del umbral en 3 sesiones* → proponer bajar `ReleaseDwell` o revisar el umbral derivado.
- *más de 20 eventos de presión al día con duración < 10 s* → proponer subir `EnterDwell` para dejar de oscilar.
- *consumo en espera por encima del baseline del perfil* → **sugerencia**, no propuesta automática: bajar brillo DC o EPP en batería, con la razón y el usuario decide.
- *presión crítica repetida con cola muy por encima del umbral* → proponer subir el umbral (el equipo tiene más capacidad de la asumida).

Cada propuesta es un diff de configuración + hipótesis + especificación de banco (qué banco, qué brazos, cuántas repeticiones, qué mejora se considera real).

**Límite de la 1.0.** El banco valida latencia, fluidez y umbrales de cola: lo que se puede medir en 5 minutos enchufado. Las propuestas de energía no se auto-aplican, porque en AC no hay vatios que medir y un tramo de espera necesita horas; se muestran como sugerencias con su justificación. La validación nocturna con el informe de batería de Windows queda para la 1.1.

**c) Validación.** `aura lab validate <id>` ejecuta el banco en A/B alternando configuración actual y propuesta, N=5, y acepta solo si la mediana mejora más del doble del ruido observado y no empeora la otra métrica. Si no, descarta y lo registra con el motivo.

**d) Adopción y reversión.** Si se acepta, escribe `config.json`, guarda el valor anterior en `lab/history.jsonl` y vigila 72 h. Si aparece regresión en la métrica objetivo, revierte solo y lo deja anotado.

**Condiciones para medir** (nunca en medio del trabajo): enchufado, sin batería por debajo del 40 %, usuario inactivo ≥ 5 min, sin reproducción de vídeo a pantalla completa, y como máximo una validación al día de hasta 5 minutos. Si no se cumplen, la propuesta queda en cola.

### 7.4 Fiabilidad

El fallo del 5 de diciembre (daemon colgado 47 h, tarea "en ejecución", cero CPU) define esta fase:

- **Latido:** `state.json` con marca de tiempo y número de iteración cada 30 s.
- **Vigilante interno:** un hilo comprueba que el bucle principal avanza; si se estanca más de 120 s, escribe el diagnóstico y termina el proceso para que lo levante el externo.
- **Vigilante externo:** segunda tarea `Aura Ensure` cada 10 minutos; ejecuta `aura ensure` (idempotente, sin consola) y arranca la tarea si el latido tiene más de 10 minutos o no hay proceso. El coste se mide antes de fijarlo: 144 ejecuciones al día deben quedar en ≤ 0,3 % de CPU media y ≤ 0,5 % de la energía diaria; si no, el intervalo sube a 20 min y el peor caso pasa a 40.
- **Diagnóstico del cuelgue:** con el build nuevo (que ya tiene pipe y latido) se registra la pila del hilo atascado antes de reiniciar. No se declara resuelto hasta reproducirlo o hasta 72 h sin repetirse.
- **Rotación de logs** a 30 días y tamaño máximo por archivo.

### 7.5 Distribución e instalación

- **Paquete:** `Aura-<versión>-win-x64.zip` con `Aura.Cli.exe`, `panel\Aura.App.exe`, `README.md`, `LICENSE` y `SHA256SUMS`.
- **Instalación:** `Aura.exe install` eleva una vez, copia a `%ProgramFiles%\Aura`, crea `Aura Agent` y `Aura Ensure`, registra el panel en el arranque del usuario (HKCU, sin admin) y muestra el perfil detectado antes de aplicar.
- **Desinstalación:** `Aura.exe uninstall` detiene tareas, restaura plan, overlay y brillo a los valores previos (guardados en la instalación), borra archivos y deja los datos solo si se pide `--keep-data`.
- **Actualización:** volver a ejecutar `install` es la vía. Es idempotente, conserva snapshot, `config.json`, `hardware.json`, telemetría e historial del laboratorio, y migra una instalación v0 existente (misma tarea, mismo snapshot) sin duplicar tareas ni perder el plan original. Un campo `schemaVersion` gobierna las migraciones.
- **Portable:** `Aura.exe portable` eleva una vez, usa `<carpeta del exe>\data` para todo y no crea tareas. Sin elevación solo permite `status`, `probe` y `bench`. Se declara como modo manual: el usuario lo arranca tras el inicio de sesión.
- **Donación:** botón en el panel y enlace en el README. Sin cuentas, sin registro, sin telemetría.
- **WinGet:** manifiesto con el ZIP cuando exista una release estable.

### 7.6 Privacidad y seguridad

- Cero red por defecto. AuraLab es local.
- El pipe acepta una lista cerrada de comandos (`status`, `mode`) y se crea con ACL para el usuario interactivo y administradores.
- No se leen documentos ni historiales. La telemetría son contadores del sistema.
- La 1.1 con clave OpenAI-compatible exportará solo agregados (percentiles, conteos, perfil), nunca nombres de procesos ni rutas, y será opt-in explícito.

## 7.7 Inteligencia sin LLM

Seis mecanismos deterministas, explicables y medibles. Ninguno usa red ni modelos.

1. **Escenario de uso.** Clasifica la sesión con señales baratas (proceso en primer plano, sesión de audio activa, pantalla completa, reparto de CPU): `videollamada`, `compilación`, `navegación`, `multimedia`, `inactivo`, `desconocido`. Cada escenario decide qué se protege y qué se domestica, y `status` lo muestra con su razón.
2. **Presupuesto de energía en batería.** En vez de EPP fijo, un lazo apunta a un presupuesto (por defecto 10,5 W) y ajusta EPP/overlay en escalones midiendo los vatios reales. Si tras tres pasos no lo cumple, se rinde, lo registra y no insiste.
3. **Palanca más barata primero.** Para el objetivo de latencia (p95 del primer plano < 8 ms) se prueba en orden: ampliar EcoQoS al fondo → modo background a la lista curada → prioridad del primer plano. Se queda en la primera que cumple; las siguientes no se aplican.
4. **Muestreo adaptativo.** Telemetría cada 60 s en calma y cada 5 s durante un evento de presión, con tope de 2 minutos por evento. Captura el pico sin pagar el coste todo el día.
5. **Calibración del ruido.** Cada A/B mide su propio suelo de ruido y exige una mejora mayor que dos desviaciones; si no hay separación, repite hasta tres veces y, si sigue sin haberla, descarta la propuesta.
6. **Detección de conflicto.** Si el overlay o el plan cambian sin que Aura los cambie, se registra como "ajuste ajeno", se reconcilia una vez y se avisa en `status`; no se pelea con el otro programa.

Presupuesto común: todo esto debe caber en < 1 % de CPU media y < 0,5 % de la energía diaria, medido en F2.

## 7.8 Lenguaje del motor: decisión medida (2026-12-08)

Medido en este equipo con el mismo arnés (`docs/reports/2026-12-08-decision-motor-rust.md`): .NET JIT 65,2 MB / 43,3 MB RSS / +81 ms sobre el suelo de arranque; NativeAOT 8,8 MB / 18,6 MB / +30 ms, pero rompe la persistencia JSON y WMI; Rust 172 KB / 7,3 MB / +15 ms, con lectura de sensores 6,9 ms p95 frente a 224 ms p95 del .NET.

**Decisión:** el motor de la 1.0 se reescribe en **Rust** (MSVC, binario único, sin runtime). El .NET queda como **oráculo** hasta demostrar paridad y como **respaldo automático** instalado en `Aura\legacy\`. El panel WPF se mantiene durante la transición porque habla el mismo pipe y el mismo `AuraStatus`; portarlo va al final.

**Arquitectura obligatoria del motor nativo:** hilo de muestreo cada 2 s (PDH/ETW; Toolhelp nunca en el camino caliente, costó el 94 % de la lectura) y decisión sobre estado cacheado, para que decidir cueste decenas de µs. Se conservan `snapshot.json` y el contrato del pipe campo por campo: si no se puede restaurar el snapshot del .NET, la desinstalación deja el equipo con el plan de Aura puesto.

**Puertas para cambiar el testigo:** paridad 100 % sobre el corpus congelado (600 muestras, 14 campos, 0 desaciertos) en AC y DC; 72 h en sombra con 0 divergencias; RSS ≤ 8 MB, arranque ≤ +30 ms sobre el suelo, decisión p95 ≤ 50 µs, muestreo ≤ 0,4 % de un núcleo; reversión automática tras 3 fallos en 24 h; actuadores validados con `aura rollback` en menos de un minuto.
## 8. Fases y criterios de aceptación

| Fase | Contenido | Aceptación medible |
|---|---|---|
| **F0 · Fiabilidad** | Latido, vigilantes, rotación, diagnóstico del cuelgue, install/uninstall verificados | 72 h sin caída; si se cuelga, `ensure` lo levanta en ≤ 25 min; `uninstall` deja plan/overlay/brillo como estaban (verificado con GUID y brillo); panel conectado < 2 s |
| **F1 · Detección** | `Aura.Hardware`, perfiles, umbrales derivados, casos sin batería/brillo/térmica | En 3 equipos distintos `aura probe` no miente; en sobremesa no aparece batería ni se toca brillo; `status` explica el perfil y su razón |
| **F2 · AuraLab** | Telemetría, propuestas de latencia/fluidez, validación A/B, adopción y reversión; energía solo como sugerencia | ≥ 3 propuestas en 72 h de uso real; ≥ 1 validada con mejora superior al ruido; 0 regresiones sin revertir |
| **F3 · Producto** | Primera ejecución, ZIP portable, panel en Inicio, donación, README con cifras | ZIP < 160 MB; instalar en equipo limpio en < 5 min; panel arranca solo; README con tablas reales |
| **F4 · Validación** | Soak 72 h, 2–3 equipos, informe final, publicación | Soak con 20 procesos sin tirones > 1 %; informe con autonomía, espera y latencia por equipo; release publicada |

Cada fase se commitea con su informe en `docs/reports/` y sus pruebas en verde.

## 9. Riesgos

| Riesgo | Mitigación |
|---|---|
| El cuelgue del 5-dic no se reproduce | Latido + vigilante externo lo contienen; el diagnóstico se captura si vuelve. No se declara resuelto sin 72 h limpias |
| Un binario sin firma asusta en SmartScreen | README con pasos, SHA256, y firma (Azure Trusted Signing) cuando haya usuarios |
| Falsos positivos de antivirus por single-file self-extract | Probar con Defender y VirusTotal antes de publicar; documentar el hash |
| Otro "optimizador" del usuario pelea con Aura | Detección de overlay/plan ajeno y aviso en `status`; Aura reconcilia, no impone |
| Solo hay un equipo para probar | F1 y F4 exigen 3 equipos; si no existen, se declara "validado en 1 equipo" en el README, sin adornos |
| AuraLab propone ruido y degrada | A/B obligatorio con umbral de ruido; reversión automática a 72 h |
| Windows 10 rompe algo | Matriz de capacidades por build; Win10 "sin probar" en el README |

## 10. Cifras ya medidas (base del producto)

- Consumo en batería: 14,15 W stock vs 11,50 W con Aura → **−2,65 W (−18,8 %)**, +47 min; R² ≥ 0,95.
- Espera moderna: 20 h 52 min = 1.277 mWh = 2,66 % de la batería.
- Fluidez (20 procesos): p95 35,0/27,3 ms → **7,0/7,5 ms**; tirones 19,2/8,5 % → **0,04/0,06 %**.
- Latencia en AC (16 procesos): `High` p95 7,2/15,3 → 1,6 ms; `AboveNormal` 20,0/18,7 → **2,1 ms**.
- Arranque en frío: mediana 131 ms, peor 159 ms (5/5).
- Panel: 0,25 % CPU oculto, 1,56 % visible; 45 MB privados.
- Equipo de referencia: 50,99 Wh de diseño, 48,05 Wh de carga completa (94 %), 4C/8T, 150 pruebas, 7.142 líneas.

## 11. Lo que queda al constructor

- Nombres de proyecto y espacios de nombres de `Aura.Hardware` y `Aura.Lab`.
- Formato exacto del JSONL de telemetría y de `hardware.json`.
- Cómo se serializa la cola de propuestas y su estado.
- Estrategia de pruebas de la detección (interfaces falsas por capacidad).
- Textos de la primera ejecución y del README.
- Cómo se mide "ruido" en el banco para el umbral de aceptación (hoy: repeticiones alternas y mediana).
