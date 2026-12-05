# Limpieza de disco — 2026-12-05

## Resultado

| | Libre |
|---|---|
| Antes | **2,62 GB** (0,55 % de 475,8 GB) |
| Después | **51,20 GB** (10,8 %) |
| Recuperado | **48,58 GB** |

El umbral crítico eran ~3 GB: por debajo, Windows empezaba a fallar al crear procesos
(`failed to spawn pwsh.exe: Acceso denegado`, pico de 27 s en WMI). Queda 17× ese margen.

## Qué se eliminó

### Caches y restos regenerables — 23,75 GB

| Bloque | GB | Por qué es seguro |
|---|---|---|
| Caches de desarrollo (npm 3,44 · rattler 2,58 · uv 1,73 · pip 0,98 · NuGet 0,65) | 9,38 | Se regeneran en el siguiente `install`/`build` |
| Entornos temporales de `runt` (4 envs pixi/conda/uv) | 6,19 | Se recrean bajo demanda |
| Caches de herramientas IA (Codex runtimes 2,16 · Hermes 1,71 · whisper 0,45) | 4,32 | Modelos y runtimes descargables |
| `%TEMP%` del usuario | 2,41 | Incluía 1,54 GB de Qoder del 29/11 y el MSI de WSL |
| Playwright: versiones antiguas de Chromium/Firefox/WebKit | 1,50 | Se conservó la más nueva de cada familia |
| Instaladores ya utilizados (FL Studio, Zed, Qoder, Node, Antigravity, OpenBot, Rune…) | 2,82 | Programas ya instalados |
| Caches de Chrome (18 perfiles, solo `Cache`/`Code Cache`) | 1,85 | No se tocó ningún perfil ni sesión |
| Papelera | 0,66 | |
| Duplicados exactos (nombre + tamaño) | 0,70 | Se conservó la copia de `Documents` sobre la de `Downloads` |

### Contenido elegido por el usuario — 26,33 GB

| Bloque | GB | Detalle |
|---|---|---|
| `Documents\boom\zo\ai hd` | 14,83 | Upscales IA de 2024 |
| `Documents\boom\zo\Hechos con IA swapface` | 4,60 | Swaps de 2024 |
| `Documents\boom\zo\vid\*_enhanced*` | 6,90 | Solo cuando existía el original en la misma carpeta |

**Conservado a propósito:** `V1_enhanced_01.mp4` (0,87 GB), porque no tiene original.
Los 16 `.vid.pg.mp4` (3,94 GB) tampoco se tocaron: se verificó que ninguno tiene original,
son el único ejemplar.

## Qué no se tocó

- `Pictures\ADAM Gráfica` (16,44 GB) — trabajo de clientes.
- `Documents\todo junto ordenar` (18,82 GB) — pendiente de decisión.
- `Downloads\SET` (7,70 GB), `Proyectos` (10,01 GB), `orden-deep` + `deep` (4,32 GB).
- `Documents\CODER Adam` (14,00 GB) — proyectos y venvs.
- `C:\ProgramData\Arturia` (10,25 GB) — instrumentos instalados.
- `hiberfil.sys` (11,95 GB) — necesario para la hibernación a 20 min medida.

## Estado tras la limpieza

- `boom\zo`: 54,39 → 29,55 GB.
- Daemon de Aura intacto (PID 23700, arrancado 04-12 18:18).
- Sin disco externo conectado: cualquier borrado adicional es irreversible.

## Pendiente de decisión

1. `Documents\todo junto ordenar` 18,8 GB — carpetas numeradas 2–8, todo de 2025.
2. Descargas temporales (SET, orden-deep, deep) 12,0 GB.
3. Un disco externo para archivar el resto en vez de borrarlo.