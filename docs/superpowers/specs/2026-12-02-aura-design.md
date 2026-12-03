# Aura — Agente autónomo de energía y fluidez para Windows 11

**Fecha:** 2026-12-02
**Estado:** propuesta para aprobación
**Equipo objetivo:** Dell Latitude 5400 · i5-8265U (4C/8T, 15 W) · 32 GB · SSD 512 GB · Windows 11 Pro 26220
**Nombre de trabajo:** Aura (cambiable)
**Alcance:** este Latitude 5400 primero; el código se mantiene portable, pero v0/v1 no incluyen onboarding multi-equipo ni firma de binario.

---

## 1. Resumen

Aura es un agente residente, autónomo y reversible que gobierna energía y fluidez en Windows 11. Su comportamiento objetivo:

- **Enchufado:** respuesta inmediata, turbo disponible, fondo domesticado, sin que el usuario tenga que activar nada.
- **Desenchufado:** máxima autonomía posible sin volver lento el equipo; ráfagas de rendimiento cuando el usuario interactúa, ahorro agresivo cuando no.
- **Siempre:** arranque automático, recuperación tras suspensión/actualizaciones, registro local, benchmark antes/después y restauración exacta.

No es una colección de tweaks de registro. Es un daemon dirigido por eventos y contexto (fuente de energía, batería, carga de CPU, app en primer plano, inactividad y temperatura), con un panel mínimo para control y evidencia.

---

## 2. Problema y evidencia medida

### 2.1 Estado actual del equipo

| Dato | Valor medido |
|---|---|
| SO | Windows 11 Pro 26220, Modern Standby S0, hibernación disponible |
| CPU | i5-8265U, 4 núcleos / 8 hilos, 1.6 GHz base, 15 W |
| RAM | 32 GB (19.4 GB libres en la medición) |
| Disco | SSD Toshiba 512 GB vía Intel RST; **14.1 GB libres (97 % lleno)** |
| Batería | 50.99 Wh de diseño, 48.05 Wh reales (**94 % de salud**) |
| Uso típico | Chrome 24 procesos / 3.7 GB; Zed 2.2 GB; editores con IA por API |
| Red | 9 ms de ping; no es cuello de botella |

### 2.2 Lo que ya está aplicado (y sus límites)

El script v11 sí aplicó ajustes ocultos del procesador, verificados con `PowerReadACValueIndex` / `PowerReadDCValueIndex`:

| Ajuste | AC | DC |
|---|---|---|
| EPP (Energy Performance Preference) | 0 | 70 |
| Performance boost mode | 2 (agresivo) | 4 (eficiente agresivo) |
| Performance boost policy | 60 | 40 |
| Core parking mín/máx | 100 / 100 | 50 / 100 |
| CPU mín/máx | 5 % / 100 % | 5 % / 100 % |

Además:

- Brillo al **100 % en AC y en DC**; `VIDEOIDLE` 600 s AC / 180 s DC; brillo adaptativo off AC / on DC.
- **Hibernar tras = 0 en ambos** (desactivado) con Modern Standby S0: riesgo real de drenaje en mochila.
- Overlay AC configurado “Max Performance”; DC “Better Battery-life”. `PowerGetEffectiveOverlayScheme` reportó “Better Battery-life” **con AC conectado**, lo que hay que reproducir y corregir.
- Acción de batería crítica: hibernar (correcto). Batería baja: 10 %.

### 2.3 Por qué los scripts v7/v8/v11 no cumplen

1. **Son estáticos.** Aplican valores AC/DC una vez; Windows ya alterna esos valores solo. No hay gobernador en tiempo real.
2. **No hay autoarranque real.** La única tarea de v11 reacciona al evento Kernel-Power 107 reactivando el mismo plan: no cambia nada. No existe tarea de logon ni clave Run.
3. **No miden.** Sin línea base ni comparación, es imposible saber qué funcionó.
4. **Meten riesgo sin ganancia demostrada:** `bcdedit` (timer tick, C-states), VBS/Credential Guard off, servicios y tareas desactivadas, prioridades MSI por registro, tweaks TCP por interfaz.
5. **No tocan los mayores consumidores:** brillo, Modern Standby, apps de fondo, presupuesto de batería, térmica.
6. **No son reversibles.** No hay snapshot ni restauración.

### 2.4 Expectativa realista

Este hardware no puede igualar a un MacBook Pro 14 (≈70 Wh + ARM). Aura puede mejorar **10–25 % la autonomía** y la fluidez percibida, y reducir drásticamente el drenaje en reposo/mochila. No puede convertir 51 Wh en 10 horas de carga pesada. El diseño prioriza resultados medibles y honestos.

---

## 3. Objetivos

1. **Autonomía:** reducir vatios en reposo y en carga ligera; eliminar drenaje en Modern Standby; objetivo +10–25 % en un test mixto reproducible.
2. **Fluidez:** dar prioridad efectiva a la app en primer plano y domesticar el fondo sin cerrar pestañas ni apps.
3. **Autonomía operativa:** instalar, arrancar, recuperarse y reaplicar solo; cero intervención diaria.
4. **Reversibilidad:** restaurar el estado original con un comando, verificado.
5. **Evidencia:** benchmark antes/después y registro local de decisiones.
6. **Producto:** panel mínimo, claro y agradable; no una consola.

## 4. No objetivos y anti-objetivos

**No objetivos (v0/v1):**
- Igualar la eficiencia de ARM o prometer 10 h de batería.
- Overclocking, undervolting por BIOS o modificación de firmware.
- Desactivar Defender, VBS, Credential Guard, servicios esenciales o Windows Update.
- “Limpiezas” de RAM, desfragmentación de SSD, tweaks de registro sin medición.
- Telemetría en la nube o cuentas.

**Anti-objetivos (si pasa, el diseño falla):**
- Que el usuario note tirones por el propio agente.
- Que una app de fondo se ralentice cuando está en primer plano.
- Que el equipo no despierte, no hiberne o pierda datos.
- Que desinstalar no devuelva el estado original.
- Que el consumo del agente supere 0.5 % de CPU o 100 MB de RAM con UI (60 MB sin UI) en reposo.

## 5. Restricciones

- Windows 11 build 26220; APIs de overlay disponibles (`PowerSetActiveOverlayScheme`).
- Ejecución elevada para cambios de energía; tarea programada al logon.
- Brillo controlable solo en el panel interno (DisplayLink/externos no).
- Sensores térmicos WMI no disponibles en este equipo; se usará PDH o se omitirá en v0.
- .NET SDK no instalado (solo runtime); se instalará .NET 8 SDK para compilar.
- El SSD al 97 % distorsiona benchmarks; liberar espacio es requisito previo a la medición final.

---

## 6. Enfoques considerados

### A. Script residente en PowerShell 7
Tarea al inicio + eventos WMI + perfiles. Rápido de iterar y auditar; pero 100–200 MB, arranque lento, manejo de eventos frágil y poca calidad de producto.

### B. Agente nativo .NET 8 + panel WPF (elegido)
Un `.exe` self-contained, sin consola, con icono de bandeja y panel. APIs nativas, 20–40 MB, event-driven, config JSON, benchmark y rollback. Más trabajo inicial, pero es el producto real y el que permite “ingeniería de alta calidad”.

### C. Híbrido .NET + CLI PowerShell
Núcleo .NET y CLI para instalar/medir/restaurar. Mejor experiencia, pero dos artefactos y más superficie de mantenimiento. Se descarta para v0; la CLI se implementa dentro del mismo ejecutable (`aura.exe --status/--bench/--restore`).

**Decisión:** B, con CLI integrada. Se construye en dos hitos: v0 núcleo medible; v1 producto con panel.

---

## 7. Arquitectura

```
Aura.App (WPF, tray + panel)
   │  named pipe local (usuario actual)
Aura.Core
   ├── Governor (máquina de estados, histéresis, políticas)
   ├── Sensors (AC/DC, batería, CPU, foreground, idle, térmica)
   ├── Actuators (overlay, plan, brillo, EcoQoS, notificaciones)
   ├── Config (JSON validado + defaults)
   ├── Journal (log local + snapshot de rollback)
   └── Bench (CPU, disco, batería, térmica)
Aura.Setup (install/uninstall/restore, tarea programada)
```

**Proceso único elevado por sesión**, iniciado por una tarea al logon, con mutex por sesión. El panel WPF corre en el mismo proceso. No hay servicio en Session 0 en v0/v1: en la pantalla de bloqueo el plan AC/DC sigue aplicándose y no se necesita UI; si no hay sesión iniciada, Aura no corre (aceptable para un equipo personal). Un watchdog (tarea con reinicio) lo relanza si cae. Multi-usuario y fast user switch no están soportados en v0/v1.

**Stack:** .NET 8 LTS, WPF, `System.Text.Json`, `Microsoft.Extensions.Logging` (archivo local), xUnit para tests. Sin dependencias de red. Publicación single-file **self-contained** win-x64 (≈150 MB en disco; RAM <100 MB con UI). Se descarta framework-dependent para no depender de instalar el Desktop Runtime.

**Estructura del repositorio:**
```
Aura/
  src/Aura.Core/
  src/Aura.App/
  src/Aura.Setup/
  tests/Aura.Core.Tests/
  docs/
  scripts/
```

---

## 8. Política de energía

Se crea un plan propio **“Aura Dynamic”** duplicando el plan Equilibrado (`powercfg /duplicatescheme`). El plan original del usuario no se modifica. Los valores ocultos se escriben con `PowerWriteACValueIndex` / `PowerWriteDCValueIndex` sobre el plan de Aura y se activan con `powercfg /setactive`.

| Ajuste | AC | DC | Razón |
|---|---|---|---|
| Overlay de energía | Max Performance (`ded574b5…`) | Better Battery-life (`961cc777…`) con ráfaga a Balanced/Max Performance | Comportamiento tipo Mac: rápido al interactuar, eficiente en reposo |
| CPU mín/máx | 5 % / 100 % | 5 % / 100 % | Permitir ráfaga; no capar el turbo |
| EPP | 0 | 70 en reposo; 30 en ráfaga | Sesgo a rendimiento vs eficiencia |
| Boost mode | 2 (agresivo) | 4 (eficiente agresivo) | Turbo disponible sin sostener calor |
| Boost policy | 60 | 40 | Equilibrio rendimiento/consumo |
| Core parking mín/máx | 100 / 100 | 50 / 100 | Todos los núcleos en AC; parking parcial en DC |
| PCIe ASPM | Off | Máximo ahorro | SSD/GPU sin latencia en AC |
| USB selective suspend | Off | On | Dispositivos estables vs ahorro |
| Wi-Fi power save | Máximo rendimiento | Máximo ahorro | Latencia vs autonomía |
| Apagar pantalla | 10 min | 3 min | Ahorro real |
| Brillo | 90 % (configurable) | 55 % (configurable) | Mayor consumidor individual |
| Brillo adaptativo | Off | Off | **Medido:** con On, Windows compensa el nivel fijado y el ahorro del panel cae de ~2,7 W a ~0,5 W. Se desactiva en el plan Aura (v0.1) |
| Suspender | 30 min | 15 min | Evitar consumo idle |
| Hibernar tras | 0 (off) | 1200 s (20 min) | Cortar drenaje en mochila (Modern Standby) |
| Wake timers | Solo importantes | Deshabilitados | Evitar despertares |
| Batería baja | — | 15 % aviso; 5 % hibernar | Protección de datos |

**Overlay:** se usa `PowerSetActiveOverlayScheme` (powrprof.dll). Si en pruebas resulta que el overlay pisa los valores del plan o no aplica de forma fiable, el fallback es activar/desactivar el plan Aura y escribir EPP con `PowerWrite*ValueIndex`. Esto se decide con medición en v0, no por fe.

**Prohibido en el diseño:** `bcdedit`, desactivar VBS/Credential Guard, servicios, Defender, tareas del sistema, tweaks TCP, prioridades MSI por registro. Nada de eso entra en Aura.

---

## 9. Gobernador autónomo

### 9.1 Muestreo
Cada 1 s: uso total de CPU (`GetSystemTimes`), CPU del proceso en primer plano, PID/window en primer plano (`GetForegroundWindow`), inactividad (`GetLastInputInfo`), batería y AC (`GetSystemPowerStatus`), tasa de descarga (`CallNtPowerInformation`), memoria (`GlobalMemoryStatusEx`), temperatura (PDH, si existe).

### 9.2 Modos
- **Auto** (por defecto): gobernador activo.
- **Performance**: overlay Max Performance, sin EcoQoS, brillo AC. Para demos/bench.
- **Eco**: overlay Better Battery-life, EcoQoS al fondo, brillo mínimo. Para emergencias.
- **Pause**: restaura el estado de Windows y no actúa; el panel sigue informando.

### 9.3 Reglas (Auto)

**AC:**
- Overlay Max Performance permanente.
- EcoQoS apagado salvo que el usuario active “fondo eficiente”.
- Sin límites de CPU.
- Térmica: si temp > 90 °C sostenida 5 s → Balanced + aviso; volver al bajar de 80 °C.

**DC:**
- Estado base Eco: overlay Better Battery-life, EPP 70, EcoQoS al fondo.
- **Seguimiento de demanda:** en batería el perfil sube a Performance cuando la app en primer plano usa > 20 % de CPU de forma sostenida 2 s, **o** hay input y la CPU total supera 50 %. Permanece ahí mientras la demanda continúe y suelta **solo tras 20 s de calma**, no al vencer un cronómetro.

  Historial: v0 usaba ráfagas de 10 s con enfriamiento de 2 min. Medido en el log: 59 ráfagas en la primera hora con el binario sin enfriamiento (una cada 15–30 s), y 4 en 8 min con el enfriamiento correcto. Ambas versiones alternaban el overlay mientras el usuario trabajaba; cada cambio reconfigura core parking y boost y el equipo nunca se asienta. El modelo de demanda elimina la alternancia por construcción: la prueba de 6 min de carga sostenida no produce **ningún** cambio de overlay.
- **Histéresis:** liberar la ráfaga tras 10 s con foreground < 10 %; duración mínima 10 s; no cambiar más de una vez cada 5 s.
- **Presupuesto:** si batería < 40 %, la ráfaga no puede ser continua: 10 s activa / 10 s en Eco bajo carga sostenida. Si < 25 %, solo ráfagas de 5 s. Si < 15 %, Eco forzado y aviso.
- **Inactividad > 120 s:** brillo al 30 %, EcoQoS al fondo, notificar solo una vez.
- **Reanudar tras suspensión:** reaplicar estado en < 2 s.

**Transiciones prohibidas:** nunca degradar la app en primer plano; nunca apagar Wi-Fi/red; nunca cerrar apps o pestañas.

### 9.4 Térmica
En v0, si el sensor no está disponible, se usa `% Processor Performance` y la frecuencia efectiva bajo carga para detectar throttling. En v1 se integra PDH térmico si el equipo lo expone.

### 9.5 Reconciliación, propiedad y brillo

- Mientras **Auto** está activo, Aura es dueño de los ajustes que gestiona. Se reconcilian al cambiar AC/DC, al reanudar, al logon y cada 60 s; si hay desvío, se reaplica a los 30 s y se registra. **Pause** desactiva toda gestión y no reaplica. El **plan activo** también se reconcilia cada 60 s (v0.1: antes solo se activaba al instalar y quedaba en Equilibrado tras reiniciar).
- Si el usuario cambia el brillo con las teclas Fn, Aura lo detecta (valor actual ≠ último aplicado) y cede el control durante 30 min o hasta el próximo cambio AC/DC. El atenuado por inactividad también cede ante un cambio manual.
- El panel muestra “control manual” cuando el usuario toma el brillo, para que no parezca que el agente está roto.
- Nunca se reaplica un ajuste que el usuario acaba de cambiar en Windows Settings sin registrarlo; el log explica el conflicto.

---

## 10. Fluidez y EcoQoS

- Se aplica `SetProcessInformation(ProcessPowerThrottling)` con `EXECUTION_SPEED` a una **lista curada** de procesos de fondo: OneDrive, Google Drive, Dropbox, Teams, Slack, Discord, Spotify, actualizadores, Adobe Background, Docker Desktop, etc.
- **Nunca** se aplica al árbol del proceso en primer plano ni a Chrome/Zed por defecto (para no arruinar la pestaña activa).
- En v1 se añade “Fluidity Guard”: si la cola de CPU o el DPC suben, se refuerza EcoQoS al fondo y se libera al normalizar. Sin subir prioridades a mano (Windows ya favorece el foreground).
- Todo cambio de EcoQoS se revierte al pasar a AC, al pasar la app a foreground o al desactivar Auto.

---

## 11. Modern Standby y batería

- `HIBERNATEIDLE` DC = 1200 s: tras 20 min en Modern Standby, hibernar. Es la corrección más importante para el drenaje en mochila.
- `RTCWAKE` DC = deshabilitado (solo temporizadores importantes).
- `STANDBYIDLE` DC = 15 min; AC = 30 min.
- Batería baja 15 % (aviso) y crítica 5 % (hibernar).
- Se conserva la acción crítica actual (hibernar).
- v1: lectura de `powercfg /sleepstudy` para reportar %/h real y ajustar.

---

## 12. Panel de usuario (v1)

- **Bandeja:** icono con color de estado (verde AC auto, azul performance, ámbar eco, gris pausa). Tooltip: modo, batería %, tiempo estimado.
- **Panel:** 420 × 560, tema oscuro, Segoe UI Variable, Mica en Win11 con fallback sólido.
  - Cabecera con anillo de batería y estado AC/DC.
  - Selector Auto / Performance / Eco / Pause.
  - Sparkline de CPU y consumo (últimos 60 s).
  - “Apps de fondo” con las 5 principales y toggle de EcoQoS por app.
  - Interruptores: ahorro de fondo, atenuar en batería, hibernar en mochila.
  - Botones: Benchmark, Restaurar, Ver registro.
  - Footer: versión, “sin telemetría”.
- Accesibilidad: contraste AA, navegación por teclado, textos en español.
- Sin publicidad, sin cuentas, sin red.

---

## 13. Instalación, autoarranque y rollback

- `Aura.exe --install` (eleva): copia a `%ProgramFiles%\Aura`, crea tarea **“Aura Agent”** al logon con máxima prioridad, retraso 10 s, reinicio 3 veces, y arranca.
- `Aura.exe --uninstall`: detiene, restaura snapshot, elimina tarea y carpeta.
- **Snapshot** en `%ProgramData%\Aura\snapshot.json`: plan activo original, GUID del plan Aura, overlay AC/DC, brillo, valores de suspensión/hibernación, tarea, config. `--restore` verifica lectura posterior.
- **Uninstall:** primero restaura y verifica; si falla, aborta el borrado y reporta. Si el plan original ya no existe, activa Equilibrado y lo registra. El plan “Aura Dynamic” se **elimina** al desinstalar.
- **Brillo:** se restaura el valor del snapshot solo si el brillo actual coincide con el último valor aplicado por Aura; si el usuario lo cambió a mano, se respeta su valor.
- **`--restore`** requiere elevación y puede ejecutarse desde el ejecutable instalado antes de desinstalar.
- Si el agente cae, el watchdog lo relanza; si cae durante Performance, el arranque siguiente restaura Balanced antes de reintentar.
- Actualizaciones de Windows: al logon/resume se revalida el plan; si desapareció, se recrea desde snapshot.

---

## 14. Seguridad y fiabilidad

- Proceso elevado, sin red, sin telemetría; logs locales en `%ProgramData%\Aura\logs` con rotación.
- Named pipe local con ACL del usuario actual; comandos cerrados (no ejecuta shell arbitrario).
- Config validada con esquema; valores fuera de rango se rechazan.
- No se toca Defender, VBS, servicios, bcdedit, red ni firewall.
- Binario sin firmar en v0 (SmartScreen puede avisar); firma opcional en v1.
- Pruebas de 72 h antes de declarar estable.

---

## 15. Medición y criterios de éxito

### 15.1 Benchmarks
- **CPU:** 30 s multi-hilo (SHA-256) + 30 s mono-hilo; MB/s.
- **Disco:** 512 MB escritura/lectura secuencial en `%TEMP%` (se omite si hay < 5 GB libres); MB/s.
- **Térmica:** 5 min de carga; frecuencia efectiva y throttling.
- **Batería sintética:** bloques alternos stock/Aura con carga fija; potencia por **regresión de la capacidad restante en el tiempo** (vatios ± error estándar y R²), no por resta de extremos. El sensor de tasa de `CallNtPowerInformation` demostró ser no fiable (5.096 mW fijos frente a ~11.000 reales).
- **Batería real:** `aura bench battery --minutes 60` mientras el usuario trabaja; compara baseline vs tuned.

### 15.2 Criterios
- +10–25 % de autonomía en el test mixto reproducible.
- Modern Standby < 2 %/h (sleepstudy).
- Sin regresión > 2 % en CPU/disco.
- Agente en reposo: < 0.5 % CPU; < 60 MB sin UI y < 100 MB con panel abierto.
- Cambio de modo < 200 ms; reanudación < 2 s.
- 72 h sin cuelgues; `--restore` deja el sistema como estaba.

### 15.3 Línea base
Antes de aplicar nada: liberar espacio del SSD (mover Downloads/Música, no borrar), ejecutar baseline, guardar JSON. Sin línea base no se declara éxito.

### 15.4 Estrategia de pruebas
- Unitarias con xUnit sobre gobernador, histéresis, presupuesto, config y filtro de procesos.
- Integración con sensores/actuadores falsos y modo dry-run (no toca el sistema).
- Pruebas destructivas (instalar/desinstalar, hibernar, desenchufar) solo en el Latitude con punto de restauración y autorización del usuario.
- Soak de 72 h en uso real antes de declarar v1 estable.

---

## 16. Roadmap

### v0 — “Núcleo medible”
- Solución .NET 8, Core, config, journal, sensores, actuadores.
- Plan Aura, overlay, brillo, EcoQoS curado.
- CLI: `status`, `apply`, `bench baseline`, `bench compare`, `restore`, `install`, `uninstall`.
- Sin UI. Entrega: informe baseline vs tuned y rollback probado.

### v1 — “Producto”
- Panel WPF + bandeja, autoarranque, watchdog.
- Térmica, Modern Standby, reglas por app, notificaciones.
- Fluidity Guard y presupuesto de batería.
- Entrega: instalador, panel, prueba de 72 h.

### v1.1 — “Pulido”
- sleepstudy, aprendizaje de apps que más drenan, exportación de informes, firma de binario.

---

## 17. Decisiones del builder (defaults)

- Nombre **Aura**; UI en español.
- Brillo DC 55 %, AC 90 % (ambos ajustables en el panel).
- EcoQoS solo a lista curada; Chrome/Zed excluidos por defecto.
- Hibernar a los 20 min en Modern Standby.
- Un proceso por sesión, tarea al logon, sin servicio Session 0.
- Alcance v0/v1: este Latitude 5400; código portable, sin onboarding ni firma.
- Self-contained ≈150 MB; RAM <100 MB con UI.
- Reconciliación cada 60 s; Pause manda.
- Restauración: el plan Aura se elimina; el brillo manual se respeta.
- Tarea elevada al logon (necesaria para automatización total).
- Plan propio “Aura Dynamic”; nunca modificar el plan del usuario.
- Sin telemetría; logs locales.

## 18. Preguntas abiertas para el usuario

1. **Pruebas destructivas:** ¿autorizas probar en este Latitude (con punto de restauración) instalación, desinstalación, hibernación y desenchufe? ¿O hay un equipo/VM de repuesto? Esto define qué puede considerarse “probado” en v0.
2. **Mochila:** ¿dejas descargas/compilaciones en curso con el portátil en la mochila? Si sí, subimos la hibernación a 30–40 min en vez de 20.
3. **Brillo en batería:** 55 % (recomendado) o 70 % (más cómodo, menos autonomía). El panel permitirá ajustarlo igualmente.
4. ¿Confirmas el objetivo realista de +10–25 % de batería y prioridad a la fluidez, en lugar de prometer 10 h?
5. ¿Instalamos .NET 8 SDK y aceptas la tarea elevada al logon? (necesario para construir y automatizar).

---

## 19. Anexo técnico

- `powrprof.dll`: `PowerSetActiveOverlayScheme`, `PowerGetActualOverlayScheme`, `PowerGetEffectiveOverlayScheme`, `PowerRead/WriteAC/DCValueIndex`, `CallNtPowerInformation`.
- Overlays verificados: Max Performance `ded574b5-45a0-4f42-8737-46345c09c238`; Better Battery-life `961cc777-2547-4f9d-8174-7d86181b8a7a`; Balanced `00000000-0000-0000-0000-000000000000` (a confirmar).
- `kernel32.dll`: `GetSystemPowerStatus`, `GetSystemTimes`, `GlobalMemoryStatusEx`, `GetForegroundWindow`, `GetWindowThreadProcessId`, `GetLastInputInfo`, `SetProcessInformation`.
- Brillo: `root/WMI` → `WmiMonitorBrightnessMethods.WmiSetBrightness`.
- Energía: `powercfg /duplicatescheme`, `/setactive`, `/export`, `/delete`; `HIBERNATEIDLE`, `RTCWAKE`, `BATACTIONCRIT`, `BATLEVELLOW`.
- Estado actual verificado: EPP AC 0 / DC 70; boost 2 / 4; core parking 100/100 y 50/100; brillo 100 % en ambos; hibernación 0 en ambos; overlay efectivo reportado Better Battery-life con AC.