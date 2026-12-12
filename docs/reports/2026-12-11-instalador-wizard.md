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
