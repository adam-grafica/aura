# R7 — Instalador Rust y paquete final

Instalador nativo como subcomandos del propio binario del daemon
(aura-probe install/uninstall/ensure), con el mismo ciclo de vida que el
oraculo .NET y reversibilidad completa. Paquete ZIP de 0,51 MB (tope 15 MB),
sin .NET.

## Que hace install (por pasos, con rollback)

1. Valida el payload (panel\Aura.Panel.exe junto al ejecutable o en --from).
2. Se eleva una sola vez con UAC si toca Program Files, tareas o plan
   (relanzamiento runas esperando al hijo; sin elevacion devuelve 3).
3. Snapshot: reutiliza el existente si su plan Aura aun existe; si no, captura
   el estado original (plan, overlay, brillo, valores DC de suspension) y lo
   guarda atomicamente en %ProgramData%\Aura\snapshot.json.
4. Plan Aura Dynamic: busca por nombre en powercfg /list; si falta, duplica
   Equilibrado (/duplicatescheme) y renombra. Aplica los 22 valores estaticos
   del oraculo (procesador, sueno, botones) con PowerWriteAC/DCValueIndex y
   activa el plan. Los 16 GUIDs de ajustes estan auditados contra
   PowerSettingIds.cs del oraculo (16/16).
5. Copia el payload a Program Files\Aura (Aura.exe, panel\Aura.Panel.exe,
   panel\aura.ico) con reintentos si el daemon anterior bloquea el archivo,
   y escribe Aura.hidden.vbs (mismo contenido que produccion, subcomando
   Rust "daemon --apply").
6. Tareas por XML + schtasks (el mismo mecanismo del oraculo): Aura Agent
   (logon +10 s, HighestAvailable, reinicio 3x1 min, via wscript/VBS) y
   Aura Ensure (calendario 10 min, ejecuta "ensure").
7. Clave Run del usuario con el panel (arranca oculto en bandeja) y entrada
   de desinstalacion en HKLM Uninstall\Aura.
8. Arranca el agente (tarea o VBS) y el panel, salvo --skip-start.

Ante cualquier paso fallido: restaura el snapshot (que de paso borra el plan
Aura recien creado), borra tareas/clave/entrada y retira los archivos.

## ensure (vigilante)

Politica pura identica a EnsurePolicy del oraculo: sin latido o proceso
ausente reinicia; latido de mas de 600 s reinicia (terminando antes el
proceso colgado); si no, no toca nada. Lee state.json del daemon Rust
(mismo formato de latido) y actua via schtasks /end + /run, con las mismas
frases de diario ("Vigilante: reiniciando el agente (...)").

## Desinstalacion

Termina y borra ambas tareas, restaura el snapshot (plan original, overlay,
brillo y valores DC; borra el plan Aura), borra la clave Run y la entrada,
y retira la carpeta del programa (salvo si el propio desinstalador corre
desde dentro de ella). El snapshot se conserva para reinstalar seguro
(como el oraculo); --purge-data borra tambien el directorio de datos,
como ultimo paso para no dejar ni el diario.

## Paquete

scripts\build-package.ps1 compila ambos binarios en release (-j 1, target
alternativo artifacts\cargo-target-r7 para no tocar el .exe de la sombra en
curso), monta payload\ y comprime:

- artifacts\dist\Aura-0.0.1-win-x64-rust.zip
- Tamano: 538957 bytes (0,51 MB; el producto .NET instalado ocupa ~230 MB)
- SHA256: c04fdcbbe582cd4940d2a2fd56ad45ec688b016b631e4384971bddeec8bcd258
- Contenido: Aura.exe (daemon+install+ensure), panel\Aura.Panel.exe,
  aura.ico, LEEME.txt. Sin runtime .NET ni descargas.

## Verificacion hechas aqui

- cargo test: 109+5 en verde (4 nuevos del instalador: politica ensure,
  parseo de powercfg /list, conversion de snapshot, XMLs/VBS).
- clippy -D warnings y fmt limpios.
- install --dry-run: exit 0 con el plan de pasos, sin tocar nada ni pedir UAC.
- Instalacion temporal completa (--skip-tasks/run/plan/start, prefijo y datos
  en TEMP): archivos y snapshot correctos (OriginalScheme = plan activo,
  AuraScheme vacio por --skip-plan).
- ensure --dry-run: sin latido -> restart=true "sin latido"; latido fresco
  de 60 s -> restart=false "latido reciente: 60 s".
- Desinstalacion temporal con --purge-data: restaura, borra prefijo y datos;
  produccion intacta despues (plan Aura Dynamic activo, tarea Aura Agent
  presente, sombra R5 viva en su PID).
- El AXIS de GUIDs de ajustes se audito contra el oraculo: 16/16.

## Pendiente (externo o ventana coordinada)

- Instalacion elevada completa de punta a punta (Program Files + plan +
  tareas) en ventana coordinada como la de R4: aqui se probo todo el codigo
  por dry-run y por instalacion temporal; el paso real escribe sobre el
  producto instalado actual y no debe hacerse en caliente.
- VM limpia: instalar, reiniciar (comprobar tareas y panel tras logon),
  desinstalar y verificar sin rastro (tareas, clave Run, entrada de
  desinstalacion, carpeta, plan y %ProgramData%\Aura). Este entorno no
  ofrece una VM gobernable; el ZIP y los comandos estan listos para ella.
- Icono incrustado en los .exe: no hay rc.exe (Windows SDK) en este entorno;
  el panel ya carga aura.ico junto a su ejecutable en tiempo de ejecucion.
- Firma de codigo (sin signtool aqui): 300-400 EUR/ano; hasta entonces
  Windows mostrara el aviso de editor desconocido habitual.
- CI/remoto: sin credenciales todavia.

## Reproduccion

~~~powershell
pwsh -File scripts\build-package.ps1
cd artifacts\dist\rust\staging
.\Aura.exe install --dry-run
.\Aura.exe ensure --data-dir $env:ProgramData\Aura --dry-run
~~~
