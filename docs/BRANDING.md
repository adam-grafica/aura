# Branding de Aura

## Concepto

«Farmear aura» es una expresión de la cultura Gen Z: ganar presencia y reputación
con carisma, seguridad y originalidad; se dice que alguien «ganó aura» cuando entra
a un lugar y se hace notar sin esfuerzo. Aura traduce esa idea al PC: **presencia
que se siente y rendimiento que se mide**, sin gritar ni llenar la pantalla de
adornos.

La marca no promete magia. El escudo representa protección y reversibilidad; el
aura esmeralda representa la mejora que se siente; el núcleo en estrella es el
punto de control donde el usuario decide. El lema es **«Windows con superpoderes»**,
pero cada superpoder debe tener una cifra detrás.

## Piezas

| Archivo | Uso |
|---|---|
| `assets/branding/aura-icon-1024.png` | Original cuadrado para documentación y tienda. |
| `assets/branding/aura-icon-256.png` | Icono de aplicación y lockup. |
| `assets/branding/aura.ico` | Icono multirresolución: 16, 24, 32, 48, 64, 128 y 256 px. |
| `assets/branding/aura-lockup.png` | Lockup horizontal para README, informes y presentaciones. |
| `assets/branding/make_icon.py` | Generador reproducible del icono (Pillow). |
| `assets/branding/make_lockup.py` | Generador reproducible del lockup (Pillow). |

El icono se dibuja, no se genera por IA: baldosa grafito, escudo plateado con
bisel, aura esmeralda con ondas y rayos, y estrella de cuatro puntas. A 16 px se
reduce a una silueta blanca con el núcleo verde; sigue siendo reconocible en la
barra de tareas y en el Explorador.

## Paleta

| Token | Hex | Uso |
|---|---|---|
| `Bg` | `#121417` | Fondo principal. |
| `Card` | `#1A1D22` | Tarjetas y lockup. |
| `Line` | `#2A2E35` | Bordes y separadores. |
| `Text` | `#ECEDEF` | Texto principal. |
| `Muted` | `#A8ADB5` | Texto secundario. |
| `Accent` | `#6AA9FF` | Enlaces, foco y línea del lockup. |
| `Good` | `#7BD88F` | Estado correcto y aura. |
| `Warn` | `#E8B25C` | Advertencia. |
| `Bad` | `#E5674F` | Error. |

La paleta coincide con la del panel WPF (`src/Aura.App/App.xaml`). No se añaden
colores nuevos sin una razón de estado.

## Tipografía y composición

- **Segoe UI Bold** para «AURA»; **Segoe UI Regular** para lema y textos.
- El lockup usa tracking amplio solo en el nombre. No se estira ni se inclina.
- Espacio libre mínimo alrededor del icono: un cuarto de su lado.
- No se cambia el escudo por otro símbolo, no se le añaden rayos externos y no se
  usa el icono sobre fondos claros sin la baldosa.

## Límite técnico conocido

Los `.exe` actuales de .NET son *single-file bundles*: el bundle vive como overlay
detrás de la última sección PE. `rcedit` y `BeginUpdateResource` reescriben el PE y
**descartan ese overlay**; por eso no se parchean los binarios instalados. El icono
se incrustará de forma nativa en el panel Rust de R6/R7 y, mientras tanto, se usa
en el lanzador, en los accesos directos y en la ventana del panel mediante
`WM_SETICON` si el lanzador lo aplica. El icono de bandeja actual lo dibuja el
propio panel en runtime.

## Voz

- Español directo, sin superlativos vacíos.
- Cada afirmación de rendimiento lleva unidad, condición y comando.
- «Reversible» significa que existe una ruta de vuelta probada, no una promesa.
- El modo gratuito es el producto completo; la donación es opcional y la clave
  OpenAI no existe hasta la 1.1.