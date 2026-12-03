# Perfil de carga real — 2026-12-03

**Ventana:** 4 minutos (48 muestras cada 5 s), enchufado, con agentes de IA en segundo plano.
**Método:** `Win32_PerfFormattedData_*` (independiente del idioma; los contadores PDH en inglés no resuelven en este Windows en español).

## Sistema

| Métrica | Media | P95 | Máximo |
|---|---|---|---|
| CPU total | 28,8 % | 95 % | 100 % |
| Cola de CPU | 1,6 | 8 | 51 hilos |
| RAM disponible | 10.953 MB | 11.333 MB | 11.393 MB |
| Páginas/s | 62,6 | 363 | 1.357 |
| Cola de disco | 0,1 | 1 | 1 |
| Disco ocupado | 10,3 % | 51 % | 75 % |

**Ráfagas por encima del 50 % de CPU: 8 de 48 muestras (17 % del tiempo).**

## Lectura

- **La RAM no es el cuello de botella.** 10,9 GB libres de 30. Con 231 procesos y 18,8 GB en uso, hay margen.
- **El problema es la ráfaga, no la media.** Media 28,8 %, pero p95 del 95 % y cola de CPU de 8 hilos en p95 (51 en el pico). Una cola de 8 significa ocho hilos esperando turno: eso es exactamente lo que se siente como "el equipo se traba".
- **El disco no molesta** (cola 1, 10 % ocupado de media). Paginación moderada y sin presión de memoria.
- **La fluidez se mide por la cola de CPU, no por el porcentaje medio.** Es el indicador que debe vigilar el `FluidityGuard`.

## Consumo por proceso (segundos de CPU en 4 min)

| Proceso | CPU (s) | Equivalente |
|---|---|---|
| Traycer | 113,5 | ~47 % de un núcleo sostenido |
| chrome (24 procesos) | 41,9 | ~17 % de un núcleo |
| audiodg | 41,3 | ~17 % de un núcleo |
| Antigravity | 18,4 | |
| Qoder | 14,6 | |
| explorer | 13,5 | |
| Zed | 10,9 | |
| MiniMax Code | 8,5 | |
| PhoneExperienceHost | 7,2 | |
| opencode-cli | 3,9 | |

## Accionables

1. **Traycer** es el mayor consumidor individual y no es una herramienta de primer plano. Candidato claro a `PROCESS_MODE_BACKGROUND` o a regla `eco` por app.
2. **audiodg** con 41 s de CPU en 4 minutos merece revisión: si no hay audio reproduciéndose, es un flujo atascado.
3. Los agentes (Qoder, Antigravity, MiniMax, opencode) suman ~45 s: son ráfagas de cómputo reales, no ruido. La política debe darles paso cuando calculan y domesticarlos cuando esperan respuesta del modelo.