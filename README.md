<p align="center">
  <img src="assets/branding/aura-icon-1024.png" alt="Aura" width="128">
</p>

<h1 align="center">Aura</h1>

<p align="center"><strong>Windows rápido y fluido, sin que tengas que tocar nada.</strong></p>

<p align="center">
  Agente de energía y fluidez para Windows 11 x64 con motor Rust: gobierna tu plan de energía,
  el brillo, el fondo y el primer plano con ajustes reales, medibles y reversibles.
  Sin LLM, sin telemetría, sin tweaks placebo.
</p>

<p align="center">
  <a href="https://github.com/adam-grafica/aura/releases/latest"><img src="https://img.shields.io/github/v/release/adam-grafica/aura?style=flat-square&color=2F6FDE" alt="Última release"></a>
  <a href="https://github.com/adam-grafica/aura/releases"><img src="https://img.shields.io/github/downloads/adam-grafica/aura/total?style=flat-square&color=2F6FDE" alt="Descargas"></a>
  <img src="https://img.shields.io/badge/Windows%2011%20x64-0078D4?style=flat-square" alt="Windows 11 x64">
  <img src="https://img.shields.io/badge/Rust-DEA584?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/adam-grafica/aura?style=flat-square" alt="Licencia MIT"></a>
</p>

---

Aura observa sensores reales (carga de CPU, presión de cola/DPC, fuente AC/DC, batería,
inactividad) y adapta el equipo al momento: rendimiento cuando lo necesitas en primer
plano, calma cuando no. Todo lo que aplica queda registrado en un snapshot y se puede
restaurar por completo desinstalando.

**Gratuito**, con donación opcional. Un solo instalador de un solo archivo, sin cuenta,
sin internet para instalar y sin nada que configurar.

## Capturas

### Instalador — un solo archivo, doble clic

<table>
  <tr>
    <td><img src="assets/screenshots/instalador-bienvenida.png" alt="Asistente de instalación de Aura: bienvenida con el equipo detectado"></td>
    <td><img src="assets/screenshots/instalador-componentes.png" alt="Asistente de instalación de Aura: componentes a instalar"></td>
  </tr>
</table>

El asistente detecta tu equipo (CPU, gráfica, RAM, red y batería si es notebook),
muestra una barra de progreso real paso a paso y, solo si hay batería, termina con la
pantalla de los 2 ajustes de Windows que quedan a tu cargo — con la guía completa
legible dentro del propio instalador, sin navegador.

### Panel en bandeja — estado en vivo, sin ruido

<table>
  <tr>
    <td><img src="assets/screenshots/panel-estado.png" alt="Panel de Aura: pantalla Estado con perfil, fluidez y primer plano en vivo"></td>
    <td><img src="assets/screenshots/panel-ajustes.png" alt="Panel de Aura: pantalla Ajustes con versión, actualizaciones y parámetros"></td>
  </tr>
</table>

<table>
  <tr>
    <td><img src="assets/screenshots/panel-bateria.png" alt="Panel de Aura: pantalla Batería con nivel, restante y autonomía estimada"></td>
    <td><img src="assets/screenshots/panel-fluidez.png" alt="Panel de Aura: pantalla Fluidez con presión, CPU y umbrales"></td>
  </tr>
</table>

Cuatro pantallas: **Estado** (perfil, fluidez, primer plano, brillo, térmica y gráfica
de CPU), **Batería** (nivel, energía restante, descarga y autonomía estimada por
pendiente real de consumo), **Fluidez** (presión del sistema y umbrales) y **Ajustes**
(versión instalada, estado de actualizaciones, parámetros efectivos de `config.json` y
acceso al editor). El pie siempre muestra la versión y, si existe una nueva, el aviso
para descargar.

## Qué hace

- **Plan de energía propio (Aura Dynamic)** creado por duplicado del plan Equilibrado,
  con valores distintos en corriente alterna y en batería, más el overlay Eco de
  Windows con salida automática por demanda.
- **Primer plano con prioridad real:** la app con el foco sube de prioridad en AC y
  vuelve a su clase original al perder el foco. En el banco de latencia bajo carga, la
  p95 bajó de ~20 ms a ~1 ms sin tirones.
- **Fondo domesticado con EcoQoS:** procesos en segundo plano de una lista curada
  (OneDrive, Spotify, Teams, actualizadores…) consumen menos cuando aprieta la presión;
  nunca se limitan el IDE, el navegador, la terminal ni tus apps de trabajo.
- **Modo Eco de batería:** por debajo del umbral (25 % por defecto) el plan pasa a Eco y
  el brillo en batería se reduce; si la demanda sostenida lo exige, sale solo.
- **Capa de red siempre despierta:** adaptador inalámbrico en máximo rendimiento
  (CA y CC) en el plan — sin ahorro de radio que cause micro-cortes.
- **Brillo que cede:** si cambias el brillo a mano, Aura respeta tu ajuste unos minutos
  y lo anota en el diario.
- **Vigilante:** cada minuto reaplica el plan y corrige el overlay/brillo si Windows u
  otro programa los movió, dejándolo en el diario.
- **Reversible siempre:** antes de tocar nada, Aura guarda un snapshot firmado de tu
  configuración. Desinstalar lo restaura todo.

## Qué no hace

- No incluye "limpiar RAM", "optimizar" de placebo ni tweaks sin mecanismo: cada ajuste
  usa APIs documentadas de Windows y es medible.
- No tiene perfiles manuales (nada de elegir «Juego» o «Desarrollo»): se adapta solo,
  por demanda real, fuente e inactividad.
- No envía telemetría, no usa LLM y no necesita cuenta ni servidor propio.
- No desactiva servicios, Windows Defender ni funciones de seguridad. Jamás toca la
  lista blanca de apps críticas del usuario.

## Instalación

1. Descarga **`Aura-0.0.1-win-x64.exe`** desde
   [la última release](https://github.com/adam-grafica/aura/releases/latest).
   Es el programa completo en un solo archivo: no hay que descomprimir nada.
2. Doble clic y sigue el asistente. Windows pedirá permiso de administrador (UAC):
   acéptalo una vez.
3. Si tu equipo tiene batería, el asistente termina con **2 ajustes en Windows**
   (la guía integrada los explica con capturas del propio sistema):
   - *Ahorro de energía* → **Nunca**
   - *Modo de energía con batería* → **Equilibrado**

   En una sobremesa sin batería, esa pantalla ni aparece: instalar y listo.
4. Aura queda en tu bandeja (icono junto al reloj) y arranca solo con Windows.

La guía completa queda guardada en `C:\Program Files\Aura\guia` (PDF y capturas),
y la configuración del usuario vive en `C:\ProgramData\Aura\config.json` —
el instalador la crea con los valores por defecto y nunca la sobrescribe al actualizar.
Desde el panel (Ajustes) puedes ajustar brillo y EcoQoS con controles táctiles y restablecer los valores principales;
el daemon la lee al arrancar.

## Actualizaciones

El panel comprueba cada día si hay una versión nueva en GitHub Releases
(`latest.json`). Si la hay, el pie del panel lo avisa en azul — un clic abre la
descarga. Para actualizar: descarga el exe nuevo y ejecútalo encima; tu
`config.json` y tu snapshot se conservan. En Ajustes puedes forzar la comprobación
cuando quieras y ver la versión instalada y el resultado.

## Desinstalar

```powershell
& "C:\Program Files\Aura\Aura.exe" uninstall
```

Restaura tu plan, overlay, brillo y suspensión originales desde el snapshot, quita
tareas e Inicio y borra la carpeta. Añade `--purge-data` para borrar también los
datos guardados.

## Desarrollo

Motor en Rust (edición 2024, toolchain fijada en `rust-toolchain.toml`), sin runtime
asíncrono: bucle de 1 Hz con hilos de `std` y APIs Win32 directas.

```
rust/
  aura-probe/   Daemon: sensores, decisión, actuadores, snapshot, instalador
  aura-panel/   Panel en bandeja (Win32 nativo, ~100 ms de arranque en caliente)
  aura-setup/   Asistente gráfico de instalación (payload incrustado)
scripts/
  build-package.ps1   Genera el exe único (y el PDF de la guía) en artifacts/dist/
  make-guia-pdf.py    PDF corporativo de la guía desde el Markdown
docs/
  GUIA-WINDOWS.md     Guía de usuario con capturas reales
  ESTADO.md           Estado vivo del proyecto
  reports/            Informes de verificación por fase
```

Requisitos para compilar: Rust estable y, para el PDF de la guía,
Python 3 con `reportlab` y `pillow`.

```powershell
# Puerta de calidad por crate
cargo test -j 1
cargo clippy --all-targets -- -D warnings

# Paquete final: un solo exe autocontenido
./scripts/build-package.ps1
# -> artifacts/dist/Aura-0.0.1-win-x64.exe
```

Cada release se publica con el workflow
[`.github/workflows/release.yml`](.github/workflows/release.yml): al crear una
etiqueta `vX.Y.Z` compila el paquete y publica el exe, el zip y `latest.json`
(manifiesto que consulta el panel, con el SHA256 del instalador).

## Estado del proyecto

- **v0.0.5** — Ajustes como panel de configuración en la app: brillo CA/DC con steppers, EcoQoS con switch y «Restablecer valores», sin abrir editores externos; toggle «Mantener activo siempre» más compacto y sin solapes.
- **v0.0.4** — «Mantener activo siempre» como toggle estilo macOS en Ajustes (riel + perilla): la fila ya no es texto plano; el clic alterna y el estado se ve de un vistazo.
- **v0.0.3** — botón «Trabajo autónomo» en Ajustes: con agentes en segundo plano, la pantalla nunca se apaga y el equipo no suspende ni hiberna (CA y CC); al desactivarlo se restauran tus timeouts anteriores.
- **v0.0.2** — el brillo manual se respeta: bajarlo a mano nunca se revierte (ahorra batería); subirlo por encima del objetivo se tolera un rato y luego vuelve al objetivo.
- **v0.0.1** — primera release pública: daemon gobernando, panel en bandeja con
  estimador de autonomía por pendiente real, instalador autocontenido con guía
  integrada y canal de actualizaciones por GitHub Releases.
- Verificación por corpus congelado (paridad con el oráculo .NET original) y
  sombra de 72 h con 0 desaciertos antes del traspaso completo a Rust.

Detalle vivo en [`docs/ESTADO.md`](docs/ESTADO.md).

## Licencia

MIT — ver [LICENSE](LICENSE). Aura es gratuito; si te sirve en el día a día,
una donación opcional será bienvenida (el canal se anunciará aquí).