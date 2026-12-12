# Guia de Windows para usuarios de Aura

Aura gobierna la energia y la fluidez de este equipo. Windows tambien trae
su propio gobernador (modo de energia, Ahorro de bateria, tiempos del plan).
Si los dos mandan a la vez, se pisan: el panel de Aura y el ajuste de Windows
se contradicen y el resultado es peor que con cualquiera de los dos solo.
Estas son las recomendaciones oficiales para usar Aura, verificadas en esta
maquina (Dell Latitude 5400, Windows 11):

## Instalacion en 1 archivo (descarga)

Descarga un solo archivo: Aura-0.0.1-win-x64.exe. Doble clic y se abre el
asistente con la marca de Aura: el trae todo dentro (daemon, panel, icono
y esta guia con capturas), no necesita descomprimir nada ni internet.

1. Bienvenida: veras tu equipo detectado (CPU, grafica, RAM, red y bateria
   si es notebook). En una sobremesa sin bateria ese apartado ni aparece.
2. Componentes: deja todo marcado (agente, panel en Inicio, plan de
   energia, optimizacion de red, modulo de bateria si aplica, abrir esta
   guia al terminar) y pulsa Instalar. Windows pedira permiso (UAC).
3. Al terminar se abre esta guia: aplica los 2 ajustes de la tabla de
   abajo (Ahorro de bateria en Nunca; modo con bateria en Equilibrado) y
   listo: Aura ya gobierna solo y su icono queda en tu bandeja.

## Que poner en Configuracion > Sistema > Energia y bateria

| Ajuste | Recomendado | Por que |
|---|---|---|
| Ahorro de energia (automatico) | **Nunca** | Aura ya ahorra (Eco, brillo 55 %/30 %, EcoQoS, apagados). El ahorro de Windows fuerza su modo al llegar al umbral: capa la CPU aunque una app necesite potencia y baja el brillo por encima de lo que Aura decidio. Dos gobernadores, peor resultado. |
| Modo de energia **con bateria** | **Equilibrado** | «Mejor eficacia energetica» fija el overlay Eco siempre; Aura necesita poder saltar a Rendimiento cuando una app lo exige aun en bateria. Equilibrado es neutral: manda Aura. |
| Modo de energia **con corriente alterna** | Maximo rendimiento o Equilibrado | Indistinto: en CA Aura trabaja en Rendimiento con demanda y el overlay lo aplica el gobernador. |
| Pantalla / suspension (CA y DC) | **Dejar como queden tras instalar** | Esa pantalla edita el esquema activo, que tras instalar es **Aura Dynamic**: CA pantalla 10 min / suspension 30 min; DC pantalla 3 min / suspension 15 min; hibernacion a los 20 min en DC. Cambiarlos es retocar el plan de Aura (la reinstalacion restablece los valores estaticos). No pongas «Nunca» en pantalla/suspension: la pantalla quedaria encendida y la bateria vuela. |

## Que pasa al desenchufar (comportamiento disenado)

1. El anillo y los vatios del panel muestran la descarga real; la autonomia
   se estima por la **pendiente real de consumo** (no por el instante).
2. Sin demanda, el perfil pasa a Eco y el brillo baja a 55 % (30 % si no
   tocas nada durante 2 minutos).
3. Si una app exige CPU de forma sostenida, el perfil vuelve a Rendimiento
   aun en bateria: fluidez primero cuando hace falta.
4. A los 3 min se apaga la pantalla, a los 15 min duerme y a los 20 min
   hiberna (consumo casi cero). Al volver, todo sigue donde estaba.

## La pagina «Recomendaciones de energia»: no aplicar ninguna

Configuracion > Sistema > Energia y bateria > Recomendaciones de energia
propone cambios genericos de Windows. Con Aura **no se aplica ninguno de
los que piden accion** (y nunca el boton «Aplicar todo»):

| Recomendacion de Windows | Que hacer | Por que |
|---|---|---|
| Modo de energia = mejor eficiencia energetica | **Ignorar** (dejar Equilibrado en bateria) | Fijaria el overlay Eco siempre y pelearia con la salida a Rendimiento por demanda de Aura. |
| Suspender a los 3 minutos | **Ignorar** | Son 3 minutos con cualquier pausa: cortaria descargas, actualizaciones y tareas largas. El valor de Aura en bateria es dormir a los 15 min (y apagar la pantalla a los 3, que es donde se ahorra de verdad sin interrumpir procesos). |
| Apagar la pantalla a los 3 minutos | **Ignorar** (ya esta) | En bateria el plan Aura ya apaga la pantalla a los 3 min; en corriente alterna son 10 min a proposito. Aplicar no cambia nada util y el texto confunde CA con DC. |
| Modo oscuro / brillo eficiente / protector desactivado / USB al apagar pantalla | Ya estan en verde: **dejar** | Son compatibles; el brillo eficiente ya cuenta el 55 % DC de Aura. Solo revisa lo de USB si cargas algo por USB con la pantalla apagada. |

Si Windows insiste con el aviso de huella de carbono, ignorarlo: con Aura
el ahorro lo hace el gobernador por demanda, no los topes fijos de esta
pagina.

## Como se ve en tu Windows (capturas reales)

Asi se ve la pagina donde hay que tocar, tal cual, en un equipo ya configurado con Aura:

![Energia y bateria](assets/guide/energia-bateria.png)

Arriba: modo de energia (CA Maximo rendimiento vale; en bateria pon Equilibrado) y los tiempos ya correctos del plan Aura. Abajo, «Ahorro de energia: Se activa a las 30 %» — ese desplegable va en **Nunca**.

![Recomendaciones de energia](assets/guide/recomendaciones.png)

La pagina de Recomendaciones: **no aplicar ninguna** ni «Aplicar todo» (el modo de eficiencia forzaria el overlay Eco contra la demanda, y suspender a los 3 minutos cortaria el trabajo; apagar pantalla a los 3 minutos en bateria ya es el valor de Aura).

## Si Windows te pisa el overlay (Ahorro de bateria)

Aura corrige solo cualquier cambio externo del overlay en su chequeo de
cada minuto y lo deja en el diario ("Overlay corregido a ..."). Si esa
linea se repite, Windows esta forzando Eco (Ahorro de bateria activado o
modo «Mejor eficacia» en bateria): aplica la tabla de arriba y dejara de
pasar. No necesitas tocar el registro ni planes a mano.

## Tu configuracion (opcional)

El daemon lee %ProgramData%\Aura\config.json al arrancar si existe
(lo crea el instalador con los valores por defecto). Claves principales:
acBrightness, dcBrightness, idleDimBrightness, batteryEcoPercent,
batteryCriticalPercent, thermalThrottleC/RecoverC, foregroundBoost
("above", "high", "off"), enableEcoQos, umbrales de presion y demanda.
Lista completa con Aura.exe config. Guardado el cambio hay que
reiniciar el agente (tarea Aura Agent) para que surta efecto.
hibernateInStandby/HibernateAfter son del plan y los fija el instalador
(20 min por defecto) a dia de hoy.

## Actualizar Aura

El panel comprueba cada dia si hay una version mas nueva (manifiesto
latest.json publicado con cada release). Si la hay, el pie del panel lo
avisa en azul («Actualizacion X disponible - clic para descargar»): un
clic abre la descarga en tu navegador. Descarga el ZIP nuevo, ejecuta
AuraSetup.exe y reinstala encima: tu config.json y tu snapshot se conservan
(no se sobrescriben), y el asistente termina igual que la primera vez,
con la guia abierta. La aplicacion automatica en segundo plano llegara
cuando el canal de releases este firmado y publicado. La version actual
va en el nombre del ZIP y la imprime Aura.exe config.

## Que no hacer

- No activistas el Ahorro de bateria de Windows «por si acaso»: con Aura va
  en tu contra (puede incluso descargar mas rapido, porque las tareas se
  alargan a media potencia en vez de terminar y dormir).
- No cambies el plan activo a uno de Windows (Equilibrado/Mejor bateria de
  fabrica): perderias los valores estaticos de Aura (EPP, boost, parking,
  tiempos). Aura reactiva su plan si detecta el cambio, pero la pelea es
  ruido innecesario.
- No uses programas de «optimizacion» de terceros con tweaks de red/CPU sin
  medir: Aura solo toca APIs documentadas y reversibles del plan de energia.

## Desinstalar

Aura.exe uninstall (elevado) restaura tu plan, overlay, brillo y tiempos
originales desde el snapshot guardado al instalar, y quita tareas y accesos.
El snapshot se conserva por seguridad; --purge-data lo borra tambien.
