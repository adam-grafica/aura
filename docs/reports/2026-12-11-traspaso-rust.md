# Traspaso a Rust gobernando (2026-12-11) y analisis de 48 h

Decision del usuario: instalar el Rust 100 % gobernando ya y analizarlo
48 h, en lugar de esperar a que termine la sombra en seco. La sombra R5
continua en paralelo: no necesita que el .NET gobierne (verifica la traza
con el binario oraculo en modo corpus --verify), asi que se relanzo contra
la copia respaldada del ejecutable .NET y sigue hasta el 2026-12-13
22:14:46 (-03:00) como estaba previsto. Dos trazas, una ventana de pared.

## Fase 0: respaldo completo

- Copia de C:\Program Files\Aura en %LOCALAPPDATA%\Aura\backup-dotnet-20261211
  (hash SHA-256 de Aura.exe identico al original) + XML de ambas tareas.
- El binario respaldado hace ademas de oraculo de la sombra tras el traspaso.

## Incidentes durante el traspaso (detectados, corregidos, documentados)

1. **Relanzamiento elevado sin subcomando.** El primer intento devolvio 2 sin
   tocar nada: el relanzamiento UAC descartaba "install" de los argumentos.
   Corregido y reempaquetado antes de reintentar.
2. **Escritura estatica fatal.** PowerWriteACValueIndex sobre VideoIdle bajo
   SUB_SLEEP devuelve 2 (ERROR_FILE_NOT_FOUND): el ajuste vive en SUB_VIDEO.
   El oraculo escribe bajo SUB_SLEEP y descarta el bool en silencio; el
   instalador Rust lo hizo fatal. Correccion: SUB_VIDEO + fallos no fatales
   con aviso en el diario (mismo criterio que el oraculo). De paso se corrijo
   el mismo subgrupo en SUSPEND_SETTINGS del snapshot del daemon.
3. **Rollback demasiado amplio (error grave, ya corregido).** Ante el fallo
   anterior, el rollback restauro el snapshot completo: activo Equilibrado,
   borro el plan Aura Dynamic de produccion y dejo el brillo a 100. Los
   binarios y el snapshot no se tocaron. Remediacion inmediata: instalador
   del propio .NET (recreo el plan por nombre, db45d939-..., y recapturo el
   snapshot; hash nuevo bebc40ce...). Rollback reescrito: solo deshace lo que
   la instalacion cambio (tareas/claves creadas, reactivacion al plan
   original capturado, borrado solo si el plan lo creo esta instalacion, y
   archivos con respaldo previo a sobrescribir). Nunca restaura el snapshot.
4. **Binario bloqueado por el daemon anterior.** schtasks /end no alcanza al
   daemon .NET lanzado por VBS (proceso huerfano desacoplado). El instalador
   ahora termina por ruta exacta los procesos que ejecutan el destino antes
   de copiar (en el hijo elevado, con permiso). La primera parada del daemon
   .NET en esta operacion requirio ademas un taskkill elevado puntual.

## Resultado (verificado tras instalar)

- Aura.exe de Program Files: 658944 bytes (Rust) frente a 68394906 (.NET).
- Procesos: daemon Rust elevado gobernando (journal: "Aura daemon iniciado
  (real).", "Pipe escuchando en Aura.Agent.v1", overlay/boost reales) y panel
  Rust en bandeja (Aura.Panel.exe, ~11 MB). Latido state.json avanzando.
- Snapshot reutilizado sin cambios (bebc40ce...): el estado original de
  2026-12-03 (recapturado en la remediacion del punto 3) sigue siendo la
  referencia de desinstalacion.
- Plan Aura Dynamic db45d939-... activo. Avisos del diario: solo los dos
  ajustes DC de botones (8183ba9a/637ea02f), que el oraculo tambien deja sin
  aplicar en silencio en esta maquina.
- Restos en Program Files: Aura.exe.bak-r7 y Aura.hidden.vbs.bak-r7 (respaldo
  previo del instalador, no borrables sin elevacion desde el shell actual) y
  los archivos del panel .NET (Aura.App.exe, .pdb, aura-tray-start.exe) ya
  sin ejecutar; se retiran en R8. La copia integra esta en Fase 0.

## Rollback a .NET si las 48 h salen mal (procedimiento probado por pasos)

1. schtasks /end + /delete de Aura Agent y Aura Ensure (o uninstall Rust).
2. Parar daemon Rust (tarea) y panel Rust.
3. Robocopy espejo desde %LOCALAPPDATA%\Aura\backup-dotnet-20261211 a
   C:\Program Files\Aura y Aura.exe uninstall del Rust si se instalo con el
   (restaura el snapshot: plan db45..., brillo original capturado).
4. Importar tareas: schtasks /create /tn "Aura Agent" /xml backup\Aura-Agent.xml /f
   (idem Ensure) y schtasks /run /tn "Aura Agent".
5. Verificar: plan Aura Dynamic activo, journal gobernando, panel WPF visible.

## Plan de analisis 48 h (sin cron ni watchdog nuevo)

- Sombra R5: verificaciones cada 30 min en shadow.log/verify-last.txt
  (puerta: 0 desaciertos; veredicto final en shadow-summary.json el dia 13).
- Diario del daemon Rust en %ProgramData%\Aura\logs\aura-20261211.log:
  mismas frases de gobernacion que el oraculo, sin errores nuevos.
- Latido state.json siempre fresco (<60 s) salvo suspensiones del equipo.
- Panel Rust: revision visual del usuario (doble clic, menu de modos,
  tres pantallas) y escalas DPI.
- Criterio de aborto: cualquier divergencia de la sombra, cuelgue del
  daemon (latido parado >10 min con proceso vivo) o regresion visible
  (brillo/plan inesperados) -> rollback de arriba y analisis de causa.
