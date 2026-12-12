# Instalador asistente, capa de red y actualizaciones (2026-12-11)

## AuraSetup.exe: el clasico de doble clic, en 1 solo archivo

Entregable: Aura-0.0.1-win-x64.exe (2860544 bytes, SHA-256
b7cf2bdb32a98ccf90f7856563ff0510519129350b381df43d72adfc4b7b8f1b), mas el
mismo exe comprimido en Aura-0.0.1-win-x64-rust.zip. El payload (daemon,
panel, icono, guia con capturas e imagen del asistente) va incrustado en
el binario (build.rs copia lo de AURA_PAYLOAD_DIR a OUT_DIR y el asistente
lo extrae a TEMP al arrancar); sin payload incrustado (build de repo) cae
al layout clasico en carpeta junto al exe.

Flujo: Bienvenida (equipo detectado: CPU con nucleos/hilos, grafica por
registro, RAM, adaptador y velocidad de enlace, bateria con diseno/real si
existe) -> Componentes -> Progreso -> Resumen. Sin bateria detectada
(GetSystemPowerStatus, flag 128) la fila de bateria nace desmarcada y
deshabilitada con su motivo; el resto aplica igual en sobremesa.
Al pulsar Instalar se relanza elevado (UAC) con los flags de los toggles y
el hijo ejecuta el mismo instalador que Aura.exe install, que abre la guia
con capturas al terminar una instalacion real.

Incidente real cazado en esta entrega: el asistente se caia al abrir
(0xc0000005 en USER32) porque la bienvenida dibujaba una linea vacia y
DrawTextW con bufer vacio revienta; corregido con guarda de texto vacio en
draw_text y verificado lanzando el exe unico desde el Escritorio.

## Capa de red (medible)

El instalador escribe en el plan Aura el modo de ahorro del adaptador
inalambrico a Rendimiento maximo en CA y DC (subgrupo 19cbb8fa...,
ajuste 12bbebe6..., indices verificados con powercfg en la maquina de
desarrollo, donde el DC heredaba ahorro medio). Es un valor estatico mas
del plan: reversible con el plan al desinstalar, sin tocar DNS, rutas ni
el ISP. Lo que Aura no hace: prometer mas velocidad de internet de la que
contrataste; lo que si hace es quitar latencia evitable (radio sin
ahorro, fondo con EcoQoS que no compite con tus apps de red).

## Sin perfiles manuales

No hay modos Juego/Desarrollo/Oficina. El gobernador se adapta por
senales reales (demanda sostenida, presion, fuente, inactividad), que es
lo que ya hace en esta maquina con navegador + IDEs de IA a la vez. Un
selector manual anadiria otro sitio donde equivocarse y no cambia las
decisiones campo a campo que verifica la sombra.

## Actualizaciones

Version unica de producto: PRODUCT_VERSION en install.rs ("0.0.1"), el ZIP
lleva la version en el nombre y Aura.exe config imprime la configuracion.
El panel chequea a diario latest.json {version, url} por WinHTTP (inerte
sin AURA_UPDATE_URL configurada): si hay version mas nueva, el pie del
panel avisa en azul y un clic abre la descarga. Actualizar hoy = bajar el
exe nuevo y correr el asistente encima (conserva config.json y snapshot).
Fase 2 con hosting y firma: descarga verificada por SHA-256 y aplicacion
desatendida con el propio asistente en modo silencioso.


## Actualizacion 2026-12-11: barra de progreso y pagina de configuracion

- Crash de arranque cazado y corregido: la bienvenida dibujaba una linea
  vacia y DrawTextW con bufer vacio revienta en USER32 (0xc0000005).
  draw_text ahora retorna ante texto vacio.
- Progreso real: el instalador reporta (porcentaje, etiqueta) por paso
  (snapshot/plan 20 %, activacion 40 %, copias, tareas, Inicio, cierre)
  y el asistente pinta barra redondeada con el porcentaje y el registro
  de pasos en vivo. Nada de puntos animados inventados.
- Tras instalar con exito y solo si hay bateria detectada, el asistente
  pasa a «Para terminar: 2 ajustes en Windows» con la captura real de
  Energia y bateria (bmp incrustado), los 2 cambios senalados y el boton
  «Listo, lo hice» hacia el resumen. Sin bateria, directo al resumen.
  Tocar la captura abre la guia completa (PDF en la carpeta guia).
- El instalador ya no abre la guia solo: queda en Archivos de programa\
  Aura\guia (GUIA-WINDOWS.pdf generado por scripts/make-guia-pdf.py desde
  el Markdown, mas las capturas) y el aviso de ruta se imprime en consola
  y diario. El exe unico lo incrustra todo (build.rs desde el staging).
- Sin perfiles manuales: la adaptacion es por demanda (senales reales),
  no por etiquetas Juego/Desarrollo.

## Actualizacion 2026-12-11 (tarde): aspecto visual del asistente

Reporte del usuario con captura: la captura de Windows se veia
aplastada y pixeleada, la marca lateral cortaba el tagline y al
instalar parpadeaban ventanas de consola. Corregido:

- Marca: aura-wizard.bmp regenerado (assets/guide/make_guide_bmps.py)
  con el tagline en dos lineas y el pie ajustado a la caja (ya no se
  corta). Verificado en pixeles sobre la ventana capturada.
- Pagina de configuracion: fuera la captura completa estirada. Ahora
  son dos detalles ampliados con la proporcion intacta (280x50 el
  desplegable «Con bateria», 245x40 el control del ahorro), rotulos
  en texto nativo nitido («1 - ... elige Equilibrado», «2 - ... elige
  Nunca») y suavizado HALFTONE al escalar (tambien en la marca).
  Tocar un detalle abre la guia PDF con la pantalla completa en HD.
  Test screenshot_rects_fit_and_keep_aspect lo blinda.
- Consola parpadeante: run_capture (powercfg/schtasks/reg del
  instalador) y el oraculo de la sombra lanzan con CREATE_NO_WINDOW
  (0x0800_0000). Sin ventanas CMD al instalar ni cada 30 min.
- Exe unico regenerado: 3928064 bytes, SHA256
  56df85253c3161ae266379229196c19b86d32bf79e0b3e77c2c9301e3984fc22,
  copiado al Escritorio y verificado abriendo la ventana.

## Actualizacion 2026-12-12: guia dentro del instalador y canal GitHub

Reporte del usuario: al tocar la captura, el PDF se abria en el
navegador y fallaba («error al cargar el documento»). Causa raiz en
dos capas, ambas corregidas:

- El PDF instalado pesaba 0 bytes: scripts/build-package.ps1 nunca
  generaba el PDF en el staging, asi que el payload incrustaba un
  archivo vacio. Ahora el paquete genera la guia con
  scripts/make-guia-pdf.py ANTES de compilar el asistente, copia las
  franjas .bmp y aborta si el PDF no supera 1 KB. Verificado:
  138692 bytes, 4 paginas (pypdf).
- Nada de navegador: el asistente tiene un visor de guia propio
  (Page::Guide). Texto completo del Markdown incrustado, limpio de
  marcado y ajustado a la caja, con titulo/subtitulos en fuentes
  reales, caja con borde, barra de desplazamiento (clic, rueda del
  raton y flechas/PageUp/PageDown) y botones Volver/Cerrar. Entran
  desde la pagina de configuracion (tocar un detalle) y desde el
  boton «Ver la guia» del resumen. Sin PDF externo ni ShellExecute.
  Tests guide_lines_are_clean_and_wrapped y guide_scroll_range_clamps.

Panel: nueva pantalla Ajustes (4a pestana) con la version instalada
siempre visible (tambien en el pie: «Aura v0.0.1 - ...»), estado de
actualizaciones, parametros efectivos leidos de config.json (brillo
CA/bateria, EcoQoS, umbrales Eco/critico, impulso, reposo), boton
«Buscar actualizaciones» (comprobacion inmediata con estado
«Buscando...»/«Estas al dia»/error visible) y boton «Editar
config.json» (Bloc de notas; crea el predeterminado si falta). El
pie del panel siempre muestra la version, y tocarlo sin aviso abre
Ajustes.

Canal de actualizaciones (GitHub Releases): el panel consulta por
defecto https://github.com/adam-grafica/aura/releases/latest/download/
latest.json (variable AURA_UPDATE_URL sigue mandando si se define).
Estrategia estandar de software: repo publico adam-grafica/aura,
release v0.0.1 con exe+zip+latest.json (version, url, sha256,
notas), y .github/workflows/release.yml para publicar las siguientes
versiones al crear una etiqueta vX.Y.Z.

Exe unico regenerado: 4173824 bytes, SHA256
3ab4c42d6e3e88c8c369a65a48c9a5ca4b18c78dc37851df98dacea8eefe7114.
