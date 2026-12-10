# Ventana de validación R4 — guion de ejecución

Estado: **ejecutada el 2026-12-10**; reinicio real pendiente. Resultados, horas y evidencias en
[`docs/reports/2026-12-10-r4-ventana.md`](reports/2026-12-10-r4-ventana.md).

## 1. Precondiciones

- Producto .NET instalado y activo: `C:\Program Files\Aura\Aura.exe` y
  `C:\Program Files\Aura\panel\Aura.App.exe`.
- Tarea `Aura Agent` en ejecución.
- Snapshot existente: `C:\ProgramData\Aura\snapshot.json`.
- Daemon Rust compilado en release: `rust\aura-probe\target\release\aura-probe.exe`.
- Equipo enchufado (AC) y sin suspensión programada.
- Consola elevada; el daemon `--apply`, el mutex `Global\Aura.Agent` y `powercfg /requests`
  la exigen.

## 2. Respaldo (antes de detener nada)

~~~powershell
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$backup = Join-Path $env:ProgramData "Aura\backups\r4-$stamp"
New-Item -ItemType Directory -Path $backup -Force | Out-Null
Copy-Item "$env:ProgramData\Aura\snapshot.json" $backup -ErrorAction Stop
Copy-Item "$env:ProgramData\Aura\state.json" $backup -ErrorAction SilentlyContinue
Copy-Item "$env:ProgramData\Aura\journal.jsonl" $backup -ErrorAction SilentlyContinue
powercfg /getactivescheme | Out-File (Join-Path $backup 'active-scheme.txt')
schtasks /Query /TN 'Aura Agent' /XML | Out-File (Join-Path $backup 'task.xml')
Get-Process Aura,Aura.App -ErrorAction SilentlyContinue |
    Select-Object Id,ProcessName,Path | Export-Csv (Join-Path $backup 'processes.csv') -NoTypeInformation
$backup
~~~

Guardar la ruta que imprime. Sin ese respaldo no se sigue.

## 3. Detener el producto

~~~powershell
schtasks /End /TN 'Aura Agent'
Stop-Process -Name Aura.App,Aura -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2
Get-Process Aura,Aura.App -ErrorAction SilentlyContinue
~~~

El último comando debe volver vacío. No se deshabilita la tarea: solo se detiene.

## 4. Arrancar el daemon Rust en modo real

~~~powershell
$daemon = Start-Process -FilePath '.\rust\aura-probe\target\release\aura-probe.exe' `
    -ArgumentList 'daemon','--apply','--pipe','Aura.Agent.v1','--mutex','Global\Aura.Agent',
                  '--data-dir',"$env:ProgramData\Aura",'--stats' `
    -PassThru -WindowStyle Hidden
$daemon.Id
~~~

Comprobar el pipe sin el panel:

~~~powershell
$pipe = [System.IO.Pipes.NamedPipeClientStream]::new('.', 'Aura.Agent.v1',
    [System.IO.Pipes.PipeDirection]::InOut)
$pipe.Connect(3000)
$writer = [System.IO.StreamWriter]::new($pipe); $writer.AutoFlush = $true
$reader = [System.IO.StreamReader]::new($pipe)
$writer.WriteLine('{"Command":"status"}')
$reader.ReadLine()
$pipe.Dispose()
~~~

Debe devolver el JSON de 22 campos. Si no conecta en 3 s, abortar y pasar al rollback.

## 5. Panel WPF contra el daemon Rust

~~~powershell
Start-Process 'C:\Program Files\Aura\panel\Aura.App.exe'
~~~

Comprobar en el panel:

1. Estado, batería, CPU, cola, plan y modo coinciden con `status`.
2. Cambiar a **Performance**, **Eco** y **Auto**; el daemon registra el cambio y aplica el
   overlay. El GUID del plan base sigue siendo Aura Dynamic: el modo no lo cambia.
3. `--apply` con boost: el diario debe registrar `Primer plano priorizado (PID …, AboveNormal)`;
   `powercfg /requests` solo muestra el modo remoto, porque el boost es prioridad de proceso.
4. Cerrar el panel y reabrirlo: reconecta sin reiniciar el daemon. Para sondear el pipe desde
   un script, cierra antes el panel: el servidor atiende a un solo cliente.
5. El icono de bandeja abre/cierra el panel y permite cambiar de modo.

## 6. Reinicio real

Reiniciar el equipo manualmente. Tras el reinicio:

- La tarea `Aura Agent` arranca el producto .NET (testigo).
- Verificar que el producto sigue funcionando y que el snapshot no cambió.
- Repetir los pasos 4–5 con el daemon Rust para la prueba de persistencia.

Si el producto .NET no arranca tras el reinicio, restaurar el respaldo antes de seguir.

## 7. Reversión destructiva controlada

Con el daemon Rust en `--apply` y el respaldo hecho:

1. Capturar el plan y el brillo actuales (`powercfg /getactivescheme`, brillo del panel).
2. Cambiar a un plan distinto y bajar el brillo desde el panel.
3. Restaurar el snapshot (`snapshot.json` del respaldo) y reiniciar el daemon Rust.
4. Verificar que el plan, el brillo y el overlay vuelven a los valores del respaldo.

El criterio es la igualdad con el respaldo, no la ausencia de errores.

## 8. Rollback

~~~powershell
Stop-Process -Id $daemon.Id -Force -ErrorAction SilentlyContinue
Copy-Item (Join-Path $backup 'snapshot.json') "$env:ProgramData\Aura\snapshot.json" -Force
schtasks /Run /TN 'Aura Agent'
Start-Sleep -Seconds 5
Get-Process Aura,Aura.App -ErrorAction SilentlyContinue
powercfg /getactivescheme
~~~

Si el snapshot no restaura o el producto no arranca, usar el instalador y el respaldo
`task.xml`. No se toca `bcdedit`, no se crean servicios y no se modifican VBS.

## 9. Criterios de éxito

- El panel WPF muestra y cambia los 22 campos servidos por el daemon Rust.
- Los modos cambian overlay, brillo y prioridad; el plan base sigue en Aura Dynamic.
- El reinicio deja el producto .NET funcionando y el snapshot intacto.
- La reversión devuelve brillo y snapshot; **falta que el daemon Rust reactive el plan base**.
- La parada limpia libera boost, pipe y mutex; el plan/overlay del producto permanecen y el
  rollback los restaura. No se consideran huérfanos mientras Aura esté instalada.

## 10. Criterios de aborto

- El pipe no conecta en 30 s.
- El panel no reconecta tras cerrarlo.
- El plan o el brillo no vuelven al respaldo.
- Cualquier fallo de arranque del producto .NET tras el reinicio.
- Cualquier pantalla azul o pérdida de datos.

En todos: ejecutar el rollback de §8 y registrar la hora, el paso y la salida exacta.