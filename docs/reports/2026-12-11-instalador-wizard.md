# Instalador asistente y canal de actualizaciones (2026-12-11)

AuraSetup.exe: asistente clasico de Windows (doble clic, sin consola) con
imagen de marca lateral (assets/branding/aura-wizard.bmp, generada por
make_wizard_image.py), paginas Bienvenida / Componentes / Progreso / Fin.

## Adaptacion al equipo (detectada, no preguntada)

- Notebook vs sobremesa por GetSystemPowerStatus (BatteryFlag). Sin bateria,
  la fila de bateria nace desmarcada y deshabilitada con su motivo; el plan
  y el rendimiento general si aplican en ambos.
- Didactico: la bienvenida lista CPU (nombre + nucleos/hilos), grafica,
  RAM, adaptador de red con su velocidad de enlace y, si hay bateria,
  capacidad de diseno/real. El resumen final repite lo activado.

## Componentes (mapean 1:1 a opciones del instalador de aura-probe)

Agente (tareas), Panel en Inicio, Plan Aura, Optimizacion de red y modulo
de bateria del plan (valores DC), y abrir la guia al terminar. Nada mas:
desmarcar un componente omite exactamente eso y nada mas.

## Capa de red (medible, sin placebo)

El instalador escribe en el plan Aura el ajuste de adaptador inalambrico
(19cbb8fa.../12bbebe6..., verificado contra powercfg en la maquina de
desarrollo) a Rendimiento maximo en CA y DC (indice 0). Antes, el DC
heredado del duplicado quedaba en Ahorro medio (2). Es reversible con el
plan (se borra al desinstalar) y no toca DNS, rutas ni nada del ISP:
Aura optimiza los estados de energia del adaptador y la contencion de CPU
de las apps de red (EcoQoS/boost), que es lo que un optimizador puede
medir de verdad (latencia de planificacion y ping).

## Perfiles: automatico, no manual

No hay modos Juego/Desarrollo/Oficina que elegir. El gobernador ya se
adapta por senales reales (demanda sostenida del primer plano, presion de
cola/DPC, fuente CA/DC, inactividad): un juego sostenido, una compilacion
o veinte pestanas con IA reciben Rendimiento + boost; el reposo recibe Eco
y EcoQoS. Un selector manual solo aniade otro sitio donde equivocarse, y
la paridad con el oraculo (14 campos) se mantendria igualmente campo a
campo en automatico. Si un dia se quiere un modo manual (p. ej. forzar
Rendimiento siempre), seria un ajuste mas en config.json, no un modo:
la decision seguiria siendo del gobernador.

## Actualizaciones (v1: aviso + descarga manual)

- Fuente unica de version: PRODUCT_VERSION ("0.0.1") en install.rs; el ZIP
  lleva la version en el nombre y Aura.exe config imprime el paquete.
- El panel chequea 1 vez al dia el manifiesto latest.json
  {version, url} por WinHTTP (URL de entorno AURA_UPDATE_URL o compilada;
  sin URL configurada no hace ninguna llamada). Si hay version mas nueva,
  el pie avisa en azul y un clic abre la descarga.
- Fase 2 (cuando haya hosting y firma): descarga y verificacion SHA-256 en
  el panel, instalacion desatendida con el propio AuraSetup en modo
  silencioso y arranque del panel actualizado. Hasta entonces, actualizar
  es descargar el ZIP nuevo y correr el asistente encima (conserva
  config.json y snapshot).

## Verificacion

- aura-setup: 4 tests (deteccion de bateria, geometria de botones,
  hit-testing de componentes, toggle de bateria deshabilitado sin bateria).
- instalador: ya no sobrescribe el panel en uso (lo termina por ruta antes
  de copiar, igual que el daemon).
