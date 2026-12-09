using System.Globalization;
using System.Security.Principal;
using System.Text.Json;
using System.Diagnostics;
using Aura.Core.Health;
using Aura.Core.Logging;
using Aura.Core.Setup;
using Aura.Core;
using Aura.Core.Actuators;
using Aura.Core.Corpus;
using Aura.Core.Bench;
using Aura.Core.EcoQos;
using Aura.Core.Governance;
using Aura.Core.Ipc;
using Aura.Core.Persistence;
using Aura.Core.Power;
using Aura.Core.Sensors;
using Aura.Core.Setup;

namespace Aura.Cli;

internal static class Program
{
    private static readonly JsonSerializerOptions JsonOptions = new() { WriteIndented = true };

    private static async Task<int> Main(string[] args)
    {
        var command = args.Length == 0 ? "status" : args[0].TrimStart('-').ToLowerInvariant();
        var flags = args.Skip(1).ToArray();

        // Comando interno del banco de fluidez: un proceso de carga que se apaga si el padre muere.
        if (command == "burn") return Burn(flags);

        try
        {
            return command switch
            {
                "status" => await StatusAsync(flags),
                "apply" => await ApplyAsync(flags),
                "daemon" => await DaemonAsync(flags),
                "restore" => await RestoreAsync(flags),
                "top" => await TopAsync(flags),
                "probe" => await ProbeAsync(flags),
                "standby" => await StandbyAsync(flags),
                "bench" => await BenchAsync(flags),
                "corpus" => await CorpusAsync(flags),
                "install" => await InstallAsync(flags),
                "uninstall" => await UninstallAsync(flags),
                "config" => Config(flags),
                "pipe-test" => PipeTest(),
                "ensure" => await EnsureAsync(flags),
                "selftest" => await SelfTestAsync(flags),   // interno: coste del bucle sin tocar el sistema
                "version" or "--version" => PrintVersion(),
                _ => Unknown(command)
            };
        }
        catch (OperationCanceledException)
        {
            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"Error: {ex.Message}");
            return 1;
        }
    }

    private static async Task<int> StatusAsync(string[] flags)
    {
        var sensors = new SystemSensorSource();
        sensors.Read();                       // primera muestra: fija la base de los contadores
        Thread.Sleep(300);
        var snapshot = sensors.Read();

        Guid activePlan = Guid.Empty;
        Guid? overlay = null;
        try
        {
            activePlan = new PowerPlanService().GetActiveScheme();
            overlay = new PowerOverlayActuator().GetActual();
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"Aviso: no se pudo leer el estado de energía ({ex.Message}).");
        }

        // Ultima espera medida: es la prueba de que la contabilidad sobrevive al cierre de tapa.
        StandbyDrainRecord? lastDrain = null;
        try
        {
            lastDrain = await new StandbyLedger().LoadLastDrainAsync(CancellationToken.None);
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"Aviso: no se pudo leer el historial de espera ({ex.Message}).");
        }

        // Presión: se prefiere el espejo del daemon (contadores ya abiertos). Si no hay, la lectura
        // directa suele seguir en "sin muestra" porque la cola tarda 6 s en abrirse.
        FluidityState? published = null;
        try { published = await new FluidityStateStore().LoadAsync(CancellationToken.None); } catch { /* sin espejo */ }

        var fresh = published is not null && DateTimeOffset.Now - published.At < TimeSpan.FromMinutes(2);
        var queueValue = fresh ? published!.QueueLength : snapshot.CpuQueueLength;
        var dpcValue = fresh ? published!.DpcPercent : snapshot.DpcPercent;
        var known = queueValue is not null || dpcValue is not null;
        var fluidity = fresh && Enum.TryParse<FluidityLevel>(published!.Level, out var publishedLevel)
            ? publishedLevel
            : FluidityGuard.Classify(queueValue, dpcValue, LoadConfig().ToFluidityThresholds());

        var levelText = !known
            ? "sin datos"
            : fluidity switch
            {
                FluidityLevel.Critical => "crítica",
                FluidityLevel.Elevated => "alta",
                _ => "normal"
            };

        if (HasFlag(flags, "--json"))
        {
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                source = snapshot.Source.ToString(),
                batteryPercent = snapshot.BatteryPercent,
                dischargeRateMw = snapshot.DischargeRateMw,
                cpuTotalPercent = Math.Round(snapshot.CpuTotalPercent, 1),
                foregroundCpuPercent = Math.Round(snapshot.ForegroundCpuPercent, 1),
                foregroundPid = snapshot.ForegroundPid,
                userActive = snapshot.UserActive,
                idleSeconds = Math.Round(snapshot.IdleTime.TotalSeconds, 1),
                brightnessPercent = snapshot.BrightnessPercent,
                temperatureC = snapshot.TemperatureC is double t ? Math.Round(t, 1) : (double?)null,
                throttleReasons = snapshot.ThrottleReasons,
                throttleKnown = snapshot.ThrottleKnown,
                thermalThrottling = snapshot.ThermalThrottling,
                cpuQueueLength = snapshot.CpuQueueLength,
                dpcPercent = snapshot.DpcPercent,
                cpuQueueLengthFromDaemon = fresh ? published!.QueueLength : null,
                fluidity = known ? fluidity.ToString() : null,
                activePlan = activePlan.ToString(),
                overlay = overlay?.ToString(),
                lastStandby = lastDrain is null
                    ? null
                    : (object)new
                    {
                        at = lastDrain.At,
                        minutes = Math.Round(lastDrain.Asleep.TotalMinutes, 1),
                        percent = lastDrain.Percent,
                        percentPerHour = lastDrain.PercentPerHour
                    },
                elevated = IsElevated()
            }, JsonOptions));
            return 0;
        }

        Console.WriteLine($"Aura status · {snapshot.Source}");
        Console.WriteLine($"  Batería:      {snapshot.BatteryPercent}%");
        Console.WriteLine($"  Descarga:     {(snapshot.DischargeRateMw is int rate ? $"{rate} mW" : "—")}");
        Console.WriteLine($"  CPU total:    {snapshot.CpuTotalPercent:0.0}%");
        Console.WriteLine($"  CPU primer plano: {snapshot.ForegroundCpuPercent:0.0}% (PID {snapshot.ForegroundPid})");
        Console.WriteLine($"  Inactividad:  {snapshot.IdleTime.TotalSeconds:0.0} s");
        Console.WriteLine($"  Brillo:       {(snapshot.BrightnessPercent >= 0 ? snapshot.BrightnessPercent + "%" : "—")}");
        Console.WriteLine($"  Temperatura:  {(snapshot.TemperatureC is double temp ? $"{temp:0.0} °C" : "no disponible")}");
        Console.WriteLine(snapshot.ThrottleKnown
            ? $"  Throttling:   {ThrottleReasons.Describe(snapshot.ThrottleReasons)}"
            : "  Throttling:   sin muestra (el daemon lo refresca cada 5 min)");

        Console.WriteLine($"  Cola CPU:     {(queueValue is double q ? $"{q:0.0} hilos" : "sin muestra")} · DPC {(dpcValue is double d ? $"{d:0.0}%" : "—")}");
        Console.WriteLine($"  Fluidez:      {levelText}{(fresh ? $" (daemon, hace {(DateTimeOffset.Now - published!.At).TotalSeconds:0} s)" : "")}");
        Console.WriteLine($"  Plan activo:  {activePlan}");
        Console.WriteLine($"  Overlay:      {overlay?.ToString() ?? "desconocido"}");
        Console.WriteLine(lastDrain is null
            ? "  Última espera: sin datos todavía"
            : $"  Última espera: {lastDrain.Percent}% en {lastDrain.Asleep.TotalMinutes:0} min " +
              $"({lastDrain.PercentPerHour:0.0} %/h · {lastDrain.At:dd/MM HH:mm})");
        Console.WriteLine($"  Elevado:      {(IsElevated() ? "sí" : "no")}");
        return 0;
    }

    private static async Task<int> ApplyAsync(string[] flags)
    {
        var dryRun = HasFlag(flags, "--dry-run");
        if (!dryRun && !RequireElevation()) return 3;

        var (config, journal, _, actuator, sensors, eco) = Build(dryRun);
        var governor = new Governor(config, sensors, actuator, new SystemClock(), journal, eco);
        await governor.TickAsync(CancellationToken.None);

        Console.WriteLine($"Perfil deseado: {governor.CurrentProfile} · {governor.LastReason}");
        return 0;
    }

    /// <summary>
    /// Vigilante externo. La tarea "Aura Ensure" lo ejecuta cada 10 minutos: es silencioso cuando
    /// el agente late y solo actúa si falta el latido, está viejo o el proceso desapareció.
    /// No usa el pipe: tiene que funcionar aunque el daemon esté colgado.
    /// </summary>
    private static async Task<int> EnsureAsync(string[] flags)
    {
        var heartbeat = new Heartbeat(Path.Combine(StoragePaths.DataDirectory, "state.json"), new SystemClock());
        var state = heartbeat.Read();

        var name = Path.GetFileNameWithoutExtension(Environment.ProcessPath ?? "Aura");
        var alive = Process.GetProcessesByName(name).Any(p => p.Id != Environment.ProcessId);

        var decision = EnsurePolicy.Decide(state, alive, DateTimeOffset.Now, TimeSpan.FromMinutes(10));
        if (!decision.Restart) return 0;

        var journal = new FileJournal(echo: false);
        journal.Write($"Vigilante: reiniciando el agente ({decision.Reason}).");

        var tasks = new TaskService();
        try
        {
            // Si el proceso existe pero no late, primero se termina: la tarea usa IgnoreNew.
            if (alive) await tasks.EndAsync(CancellationToken.None);
            await tasks.RunAsync(CancellationToken.None);
            return 0;
        }
        catch (Exception ex)
        {
            journal.Write($"Vigilante: no se pudo reiniciar: {ex.Message}");
            return 1;
        }
    }

    private static async Task<int> DaemonAsync(string[] flags)
    {
        var dryRun = HasFlag(flags, "--dry-run");
        if (!dryRun && !RequireElevation()) return 3;

        using var mutex = new Mutex(initiallyOwned: true, @"Global\Aura.Agent", out var createdNew);
        if (!createdNew)
        {
            Console.Error.WriteLine("Aura ya se está ejecutando en esta máquina.");
            return 2;
        }

        var (config, journal, plans, actuator, sensors, eco) = Build(dryRun);

        // El actuador de prioridad vive lo que vive el daemon: al salir restaura la clase original
        // del proceso que tuviera el foco, porque esa prioridad persistiria tras nuestra muerte.
        using var boost = dryRun ? null : new ForegroundBoostActuator();
        var governor = new Governor(config, sensors, actuator, new SystemClock(), journal, eco, boost);
        var snapshots = new JsonSnapshotStore();
        var standby = new StandbyLedger();
        var batteryLog = new BatterySampleLog();
        var fluidityStore = new FluidityStateStore();
        var nextFluidityPublish = DateTimeOffset.MinValue;
        int? lastThrottle = null;
        var capacity = new BatteryCapacitySensor();
        var nextStandbyMark = DateTimeOffset.MinValue;
        var nextBatterySample = DateTimeOffset.MinValue;
        PowerSource? lastStandbySource = null;
        int? savedBrightness = null;

        // El plan de Aura debe estar activo: si algo lo cambia (o el equipo arranca en otro),
        // el daemon lo recupera al iniciar y lo revalida cada minuto.
        var auraPlan = (await snapshots.LoadAsync(CancellationToken.None))?.AuraScheme;
        var nextPlanCheck = DateTimeOffset.MinValue;
        governor.HibernateRequested += () =>
        {
            journal.Write("Batería crítica: solicitando hibernación.");
            if (!dryRun) System.Diagnostics.Process.Start("shutdown", "/h");
        };

        using var cancellation = new CancellationTokenSource();
        Console.CancelKeyPress += (_, eventArgs) =>
        {
            eventArgs.Cancel = true;
            cancellation.Cancel();
        };

        journal.Write($"Aura daemon iniciado ({(dryRun ? "dry-run" : "real")}).");

        // Higiene del diario: 30 días bastan para reconstruir un incidente.
        (journal as FileJournal)?.Purge(DateTimeOffset.Now, 30);

        // Latido y vigilante: el latido lo lee "aura ensure"; el vigilante detecta una vuelta
        // que se quedó colgada sin bloquear el hilo (un cuelgue total lo cubre la tarea externa).
        var heartbeat = new Heartbeat(Path.Combine(StoragePaths.DataDirectory, "state.json"), new SystemClock());
        var watchdog = new StallWatchdog(TimeSpan.FromSeconds(150), new SystemClock());

        // Panel: el daemon es el único que lee sensores y manda; el pipe solo expone estado y
        // el cambio de modo. Lista cerrada de comandos en AuraIpc.Commands.
        var startedAt = DateTimeOffset.Now;
        var ipc = new AuraIpcServer(request => HandleIpc(request, governor, sensors, journal, startedAt));
        _ = Task.Run(() => ipc.RunAsync(cancellation.Token));

        // Contabilidad de suspensión: si el marcador previo es antiguo, el equipo estuvo dormido.
        if (!dryRun && await standby.LoadAsync(CancellationToken.None) is StandbyRecord previous)
        {
            var resumedAt = DateTimeOffset.Now;
            var resumed = sensors.Read();
            var drain = StandbyLedger.ComputeDrain(
                previous,
                new StandbyRecord(resumedAt, resumed.Source, resumed.BatteryPercent, capacity.ReadRemainingCapacityMwh() ?? 0));

            if (StandbyLedger.ShouldReport(drain))
            {
                journal.Write(
                    $"Reanudado tras {drain!.Asleep.TotalMinutes:0} min: {drain.Percent}% de batería ({drain.PercentPerHour:0.0} %/h en espera).");
            }
        }

        var lastTickAt = DateTimeOffset.Now;
        var exitCode = 0;
        var consecutiveFailures = 0;

        while (!cancellation.IsCancellationRequested)
        {
            try
            {
                var tickAt = DateTimeOffset.Now;
                if (!dryRun && tickAt - lastTickAt > TimeSpan.FromMinutes(2))
                {
                    await ReportStandbyAsync(standby, capacity, sensors, journal, cancellation.Token);
                }
                lastTickAt = tickAt;

                await governor.TickAsync(cancellation.Token);
                watchdog.Pulse();

                if (!dryRun && auraPlan is Guid plan && DateTimeOffset.Now >= nextPlanCheck)
                {
                    nextPlanCheck = DateTimeOffset.Now.AddMinutes(1);
                    try
                    {
                        if (await plans.ExistsAsync(plan, cancellation.Token) && plans.GetActiveScheme() != plan)
                        {
                            await plans.ActivateAsync(plan, cancellation.Token);
                            journal.Write($"Plan Aura reactivado ({plan}).");
                        }
                    }
                    catch (Exception ex)
                    {
                        journal.Write($"No se pudo verificar el plan Aura: {ex.Message}");
                    }
                }

                // Evidencia de limitación térmica: el sensor tarda ~12 s y se refresca cada 5 min,
                // así que se deja escrito el valor real cuando llega y cada vez que cambia.
                if (!dryRun)
                {
                    var probe = sensors.Read();
                    var throttle = probe.ThrottleKnown ? (int?)probe.ThrottleReasons : null;
                    if (throttle is int nowThrottle && nowThrottle != lastThrottle)
                    {
                        lastThrottle = nowThrottle;
                        journal.Write(
                            nowThrottle == 0
                                ? "Térmica: el procesador no está limitando (0)."
                                : $"Térmica: limitación activa ({nowThrottle}): {ThrottleReasons.Describe((uint)nowThrottle)}.");
                    }
                }

                // Espejo de presión para la consulta de estado: el daemon ya tiene los contadores
                // abiertos, así que publicarlos evita que cada consulta pague el calentamiento de 6 s.
                if (!dryRun && DateTimeOffset.Now >= nextFluidityPublish)
                {
                    nextFluidityPublish = DateTimeOffset.Now.AddSeconds(10);
                    try
                    {
                        var live = sensors.Read();
                        await fluidityStore.SaveAsync(
                            new FluidityState(DateTimeOffset.Now, live.CpuQueueLength, live.DpcPercent,
                                governor.Fluidity.ToString()),
                            cancellation.Token);
                    }
                    catch (Exception ex)
                    {
                        journal.Write($"No se pudo publicar el estado de fluidez: {ex.Message}");
                    }
                }
                // Serie de batería: solo en batería, un punto por minuto. Con esto se puede
                // separar el tramo en espera del tramo hibernado al reconstruir la ausencia.
                if (!dryRun && DateTimeOffset.Now >= nextBatterySample)
                {
                    nextBatterySample = DateTimeOffset.Now.AddMinutes(1);
                    try
                    {
                        var sample = sensors.Read();
                        if (sample.Source == PowerSource.Battery && sample.BatteryPercent >= 0)
                        {
                            await batteryLog.AppendAsync(
                                new BatterySample(DateTimeOffset.Now, sample.BatteryPercent,
                                    capacity.ReadRemainingCapacityMwh() ?? 0),
                                cancellation.Token);
                        }
                    }
                    catch (Exception ex)
                    {
                        journal.Write($"No se pudo guardar la muestra de batería: {ex.Message}");
                    }
                }

                if (!dryRun && DateTimeOffset.Now >= nextStandbyMark)
                {
                    nextStandbyMark = DateTimeOffset.Now.AddMinutes(2);
                    try
                    {
                        var mark = sensors.Read();
                        var sourceChanged = lastStandbySource != mark.Source;
                        lastStandbySource = mark.Source;

                        // Solo interesa el marcador en batería: es el que sobrevive al cierre de tapa.
                        if (mark.Source == PowerSource.Battery || sourceChanged)
                        {
                            await standby.SaveAsync(
                                new StandbyRecord(DateTimeOffset.Now, mark.Source, mark.BatteryPercent,
                                    capacity.ReadRemainingCapacityMwh() ?? 0),
                                cancellation.Token);
                        }
                    }
                    catch (Exception ex)
                    {
                        journal.Write($"No se pudo guardar el marcador de espera: {ex.Message}");
                    }
                }

                if (!dryRun && governor.LastBrightnessApplied is int brightness && brightness != savedBrightness)
                {
                    var snapshot = await snapshots.LoadAsync(cancellation.Token);
                    if (snapshot is not null)
                        await snapshots.SaveAsync(snapshot with { LastAuraBrightness = brightness }, cancellation.Token);
                    savedBrightness = brightness;
                }

                if (!dryRun)
                {
                    heartbeat.Beat("reconcile");

                    if (watchdog.Evaluate())
                    {
                        journal.Write($"El bucle lleva {watchdog.SinceLastPulse.TotalSeconds:0} s sin avanzar: se reinicia.");
                        exitCode = 4;
                        break;
                    }
                }

                consecutiveFailures = 0;
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (Exception ex)
            {
                consecutiveFailures++;
                journal.Write($"Tick fallido ({consecutiveFailures}): {ex.Message}");

                if (consecutiveFailures >= 3)
                {
                    journal.Write("Tres fallos seguidos: se deja que la tarea programada reinicie el agente.");
                    exitCode = 4;
                    break;
                }
            }

            try
            {
                await Task.Delay(TimeSpan.FromSeconds(1), cancellation.Token);
            }
            catch (OperationCanceledException)
            {
                break;
            }
        }

        boost?.Release();
        await eco.ReleaseAllAsync(CancellationToken.None);
        journal.Write("Aura daemon detenido.");
        return exitCode;
    }


    /// <summary>
    /// Atiende al panel. Se ejecuta en el hilo del pipe: lee sensores una vez y devuelve el
    /// estado; para "mode" cambia el modo del gobernador. Nada más se acepta.
    /// </summary>
    private static AuraReply HandleIpc(
        AuraRequest request, Governor governor, ISensorSource sensors, IJournal journal, DateTimeOffset startedAt)
    {
        switch (request.Command.ToLowerInvariant())
        {
            case "status":
                return new AuraReply(true, Status: BuildIpcStatus(governor, sensors, startedAt));

            case "mode":
                if (!Enum.TryParse<AuraMode>(request.Argument, ignoreCase: true, out var mode))
                    return new AuraReply(false, "Modo inválido (Auto, Performance, Eco o Pause).");

                governor.Mode = mode;
                journal.Write($"Modo desde el panel: {mode}.");
                return new AuraReply(true, Status: BuildIpcStatus(governor, sensors, startedAt));

            default:
                return new AuraReply(false, "Comando no permitido.");
        }
    }

    private static AuraStatus BuildIpcStatus(Governor governor, ISensorSource sensors, DateTimeOffset startedAt)
    {
        var snapshot = sensors.Read();
        var capacity = new BatteryCapacitySensor();

        string? foregroundName = null;
        if (snapshot.ForegroundPid > 0)
        {
            try { foregroundName = System.Diagnostics.Process.GetProcessById(snapshot.ForegroundPid).ProcessName; }
            catch { /* proceso terminado */ }
        }

        return new AuraStatus(
            snapshot.Source.ToString(),
            snapshot.BatteryPercent,
            capacity.ReadRemainingCapacityMwh(),
            capacity.ReadFullChargeCapacityMwh(),
            snapshot.DischargeRateMw,
            governor.Mode.ToString(),
            governor.CurrentProfile.ToString(),
            governor.Fluidity.ToString(),
            snapshot.CpuQueueLength,
            snapshot.DpcPercent,
            snapshot.BrightnessPercent,
            snapshot.TemperatureC,
            snapshot.ThermalThrottling,
            snapshot.ThrottleKnown,
            Math.Round(snapshot.IdleTime.TotalSeconds, 1),
            snapshot.ForegroundPid,
            foregroundName,
            (int)(DateTimeOffset.Now - startedAt).TotalSeconds,
            Math.Round(snapshot.CpuTotalPercent, 1),
            Math.Round(snapshot.ForegroundCpuPercent, 1));
    }

    private static async Task<int> RestoreAsync(string[] flags)
    {
        var dryRun = HasFlag(flags, "--dry-run");
        if (!dryRun && !RequireElevation()) return 3;

        var journal = new FileJournal();
        var store = new JsonSnapshotStore();

        if (dryRun)
        {
            var snapshot = await store.LoadAsync(CancellationToken.None);
            Console.WriteLine(snapshot is null
                ? "No hay snapshot guardado."
                : JsonSerializer.Serialize(snapshot, JsonOptions));
            return 0;
        }

        var actuator = new CompositeActuator(new PowerOverlayActuator(), new BrightnessActuator(), new EcoQosActuator());
        var service = new SnapshotService(new PowerPlanService(), actuator, store, journal, new SystemClock());
        var restored = await service.RestoreAsync(CancellationToken.None);
        Console.WriteLine($"Restaurado el plan {restored.OriginalScheme}.");
        return 0;
    }

    /// <summary>
    /// Atribucion de carga en vivo: quien consume CPU, IO y RAM durante una ventana, y como se
    /// comporta la cola de CPU (el indicador que de verdad explica la sensacion de fluidez).
    /// </summary>
    /// <summary>
    /// Consumo real por tramo según el informe de batería de Windows: separa espera moderna (S0) de
    /// suspensión (S4), que es justo lo que un marcador propio no puede ver si el proceso se congela.
    /// </summary>
    private static async Task<int> StandbyAsync(string[] flags)
    {
        var asJson = HasFlag(flags, "--json");
        var phases = await Task.Run(() => new BatteryReportReader().Read());

        if (phases.Count == 0)
        {
            Console.Error.WriteLine("No se pudo leer el informe de batería de Windows.");
            return 1;
        }

        var sleeping = phases.Where(phase => phase.IsSleeping).ToArray();
        var episode = BatteryReportReader.LastSleepEpisode(phases);

        if (asJson)
        {
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                phases = sleeping.Select(phase => new
                {
                    kind = phase.Kind,
                    start = phase.Start,
                    minutes = Math.Round(phase.Duration.TotalMinutes, 1),
                    onBattery = !phase.OnAc,
                    chargePercent = phase.FullChargeMWh > 0 ? Math.Round(100.0 * phase.ChargeMWh / phase.FullChargeMWh, 1) : 0,
                    dischargeMWh = phase.DischargeMWh,
                    watts = Math.Round(phase.Watts, 2),
                    percentPerHour = Math.Round(phase.PercentPerHour, 2)
                }),
                lastEpisode = new
                {
                    hours = Math.Round(episode.Sum(phase => phase.Duration.TotalHours), 2),
                    dischargeMWh = Consumed(episode),
                    percent = episode.FirstOrDefault() is UsagePhase first && first.FullChargeMWh > 0
                        ? Math.Round(100.0 * Consumed(episode) / first.FullChargeMWh, 2)
                        : 0
                }
            }, JsonOptions));
            return 0;
        }

        Console.WriteLine("Aura standby · tramos de espera registrados por Windows");
        Console.WriteLine();
        Console.WriteLine($"{"INICIO",-17}{"FASE",-18}{"DURACION",-12}{"FUENTE",-8}{"CARGA",8}{"CONSUMO",12}{"%/h",8}");

        foreach (var phase in sleeping.TakeLast(12))
        {
            var label = phase.Kind == "ConnectedStandby" ? "Espera moderna" : "Suspendido";
            var duration = phase.Duration.TotalHours >= 1
                ? $"{(int)phase.Duration.TotalHours} h {phase.Duration.Minutes:00} min"
                : $"{phase.Duration.Minutes} min {phase.Duration.Seconds:00} s";
            var charge = phase.FullChargeMWh > 0 ? $"{100.0 * phase.ChargeMWh / phase.FullChargeMWh:0} %" : "—";

            // Con el cargador puesto el informe trae descarga negativa (está cargando): no es consumo.
            var watts = phase.OnAc || phase.DischargeMWh <= 0 ? "—" : $"{phase.Watts:0.00} W";
            var rate = phase.OnAc || phase.DischargeMWh <= 0 ? "—" : $"{phase.PercentPerHour:0.00}";

            Console.WriteLine(
                $"{phase.Start,-17:dd/MM HH:mm:ss}{label,-18}{duration,-12}{(phase.OnAc ? "red" : "batería"),-8}{charge,8}" +
                $"{watts,12}{rate,8}");
        }

        if (episode.Count > 0)
        {
            var hours = episode.Sum(phase => phase.Duration.TotalHours);
            var used = Consumed(episode);
            var full = episode[0].FullChargeMWh;
            var percent = full > 0 ? 100.0 * used / full : 0;

            Console.WriteLine();
            Console.WriteLine(
                $"Última ausencia: {hours:0.0} h · {used} mWh ({percent:0.0} % de la batería) · " +
                $"equivalente a {used / 1000.0 / hours:0.00} W de media");
        }

        return 0;
    }
    /// <summary>
    /// Energía realmente consumida en el episodio. Windows anota el total de la ausencia como valor
    /// negativo en la fila de reanudación (y negativo también cuando está cargando), así que solo
    /// cuentan las descargas positivas; si no, la suma se anula a sí misma.
    /// </summary>
    /// <summary>Potencia media de un conjunto de tramos que sí descargaron batería.</summary>
    private static double WattsOf(IReadOnlyList<UsagePhase> phases)
    {
        var hours = phases.Sum(phase => phase.Duration.TotalHours);
        if (hours <= 0) return 0;
        return phases.Where(phase => phase.DischargeMWh > 0).Sum(phase => phase.DischargeMWh) / 1000.0 / hours;
    }

    private static int Consumed(IReadOnlyList<UsagePhase> phases) =>
        phases.Where(phase => phase.DischargeMWh > 0).Sum(phase => phase.DischargeMWh);

    /// <summary>
    /// Mide el retraso de un temporizador de 10 ms: es lo que el usuario percibe como tirón cuando
    /// el sistema está ocupado. No cambia nada del equipo; solo observa.
    /// </summary>
    private static async Task<int> ProbeAsync(string[] flags)
    {
        var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "30", out var parsed)
            ? Math.Clamp(parsed, 5, 600)
            : 30;

        // La cola tarda ~6 s en abrirse en este equipo; se calienta antes de medir para no
        // atribuirle a la carga un retraso que es del propio instrumento.
        var pressure = new PressureSensor();
        pressure.EnsureOpen();
        var warmup = DateTimeOffset.Now.AddSeconds(12);
        while (DateTimeOffset.Now < warmup && pressure.Current.QueueLength is null)
            await Task.Delay(200).ConfigureAwait(false);

        var overshoots = new List<double>(seconds * 100);
        var queues = new List<double>();
        var dpcs = new List<double>();
        var nextSensor = DateTimeOffset.MinValue;
        var deadline = DateTimeOffset.Now.AddSeconds(seconds);

        while (DateTimeOffset.Now < deadline)
        {
            var watch = System.Diagnostics.Stopwatch.StartNew();
            Thread.Sleep(10);
            watch.Stop();

            overshoots.Add(Math.Max(0, watch.Elapsed.TotalMilliseconds - 10));

            if (DateTimeOffset.Now >= nextSensor)
            {
                nextSensor = DateTimeOffset.Now.AddSeconds(1);
                var sample = pressure.Current;
                if (sample.QueueLength is double q) queues.Add(q);
                if (sample.DpcPercent is double d) dpcs.Add(d);
            }
        }

        static double Percentile(List<double> values, double p)
        {
            if (values.Count == 0) return 0;
            var sorted = values.OrderBy(value => value).ToArray();
            return sorted[Math.Min(sorted.Length - 1, (int)Math.Floor(sorted.Length * p))];
        }

        var p50 = Percentile(overshoots, 0.50);
        var p95 = Percentile(overshoots, 0.95);
        var p99 = Percentile(overshoots, 0.99);
        var max = overshoots.Count == 0 ? 0 : overshoots.Max();
        var stutters = overshoots.Count(value => value > 25);

        if (HasFlag(flags, "--json"))
        {
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                seconds,
                samples = overshoots.Count,
                overshootMsP50 = Math.Round(p50, 2),
                overshootMsP95 = Math.Round(p95, 2),
                overshootMsP99 = Math.Round(p99, 2),
                overshootMsMax = Math.Round(max, 1),
                stutterPercent = overshoots.Count == 0 ? 0 : Math.Round(100.0 * stutters / overshoots.Count, 2),
                queueMean = Math.Round(queues.Count == 0 ? 0 : queues.Average(), 2),
                queueP95 = Math.Round(Percentile(queues, 0.95), 2),
                dpcMeanPercent = Math.Round(dpcs.Count == 0 ? 0 : dpcs.Average(), 2)
            }, JsonOptions));
            return 0;
        }

        Console.WriteLine($"Aura probe · {seconds} s · {overshoots.Count} muestras");
        Console.WriteLine($"Retraso del temporizador: p50 {p50:0.00} ms · p95 {p95:0.00} ms · p99 {p99:0.00} ms · máx {max:0.0} ms");
        Console.WriteLine($"Tirones (>25 ms): {stutters} ({100.0 * stutters / Math.Max(1, overshoots.Count):0.0} %)");
        Console.WriteLine($"Cola media {queues.Count switch { 0 => 0, _ => queues.Average() }:0.00} · p95 {Percentile(queues, 0.95):0.00} · DPC medio {dpcs.Count switch { 0 => 0, _ => dpcs.Average() }:0.00} %");
        return 0;
    }
    /// <summary>
    /// Comando interno de medida: ejecuta el bucle de decisión del gobernador a 1 Hz con el
    /// actuador de pruebas, sin mutex, sin pipe y sin tocar el sistema. Emite una sola línea JSON
    /// con el coste del tick, el RSS pico y la CPU consumida. Sirve para comparar JIT y AOT con
    /// el mismo protocolo mientras el daemon real sigue funcionando.
    /// </summary>
    private static async Task<int> SelfTestAsync(string[] flags)
    {
        var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "15", out var parsed)
            ? Math.Clamp(parsed, 5, 120)
            : 15;

        // Sin leer config.json: la medida debe cargar lo mismo en JIT y en AOT.
        var config = new AuraConfig();
        var sensors = new TimedSensorSource(new SystemSensorSource());
        var governor = new Governor(
            config, sensors, new DryRunActuator(), new SystemClock(), new NullJournal(),
            new NoopEcoQosCoordinator());

        var process = System.Diagnostics.Process.GetCurrentProcess();

        // Primer tick descartado: abre los contadores PDH y calienta las consultas WMI, igual que
        // el arranque del daemon. Se informa aparte como coste en frío.
        var warmupWatch = System.Diagnostics.Stopwatch.StartNew();
        await governor.TickAsync(CancellationToken.None);
        warmupWatch.Stop();

        var ticks = new List<double>(seconds);
        var reads = new List<double>(seconds);
        var decisions = new List<double>(seconds);
        var cpuStart = process.TotalProcessorTime;
        var elapsed = System.Diagnostics.Stopwatch.StartNew();

        for (var i = 0; i < seconds; i++)
        {
            var tickWatch = System.Diagnostics.Stopwatch.StartNew();
            await governor.TickAsync(CancellationToken.None);
            tickWatch.Stop();

            var tickMs = tickWatch.Elapsed.TotalMilliseconds;
            ticks.Add(tickMs);
            reads.Add(sensors.LastReadMs);
            decisions.Add(Math.Max(0, tickMs - sensors.LastReadMs));

            // 1 Hz sin acumular deriva: el objetivo es el siguiente múltiplo de segundo.
            var wait = (i + 1) * 1000.0 - elapsed.Elapsed.TotalMilliseconds;
            if (wait > 1) await Task.Delay(TimeSpan.FromMilliseconds(wait));
        }

        elapsed.Stop();
        var cpuUsed = process.TotalProcessorTime - cpuStart;
        process.Refresh();

        static double Percentile(List<double> values, double p)
        {
            if (values.Count == 0) return 0;
            var sorted = values.OrderBy(value => value).ToArray();
            return sorted[Math.Min(sorted.Length - 1, (int)Math.Floor(sorted.Length * p))];
        }

        var elapsedMs = Math.Max(1.0, elapsed.Elapsed.TotalMilliseconds);

        // Utf8JsonWriter no usa reflexión: funciona igual bajo JIT y bajo NativeAOT.
        using var buffer = new MemoryStream();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteString("command", "selftest");
            writer.WriteNumber("seconds", seconds);
            writer.WriteNumber("iterations", ticks.Count);
            writer.WriteNumber("warmupMs", Math.Round(warmupWatch.Elapsed.TotalMilliseconds, 2));
            writer.WriteNumber("tickMsP50", Math.Round(Percentile(ticks, 0.50), 3));
            writer.WriteNumber("tickMsP95", Math.Round(Percentile(ticks, 0.95), 3));
            writer.WriteNumber("tickMsMax", Math.Round(ticks.Count == 0 ? 0 : ticks.Max(), 3));
            writer.WriteNumber("sensorReadMsP50", Math.Round(Percentile(reads, 0.50), 3));
            writer.WriteNumber("sensorReadMsP95", Math.Round(Percentile(reads, 0.95), 3));
            writer.WriteNumber("decisionMsP50", Math.Round(Percentile(decisions, 0.50), 3));
            writer.WriteNumber("decisionMsP95", Math.Round(Percentile(decisions, 0.95), 3));
            writer.WriteNumber("rssPeakMb", Math.Round(process.PeakWorkingSet64 / 1048576.0, 2));
            writer.WriteNumber("rssCurrentMb", Math.Round(process.WorkingSet64 / 1048576.0, 2));
            writer.WriteNumber("privateMb", Math.Round(process.PrivateMemorySize64 / 1048576.0, 2));
            writer.WriteNumber("gcHeapMb", Math.Round(GC.GetTotalMemory(false) / 1048576.0, 2));
            writer.WriteNumber("cpuMs", Math.Round(cpuUsed.TotalMilliseconds, 1));
            writer.WriteNumber("cpuPercentOneCore", Math.Round(100.0 * cpuUsed.TotalMilliseconds / elapsedMs, 2));
            writer.WriteNumber("elapsedMs", Math.Round(elapsedMs, 1));
            writer.WriteNumber("cores", Environment.ProcessorCount);
            writer.WriteString("finalProfile", governor.CurrentProfile.ToString());
            writer.WriteEndObject();
        }

        Console.WriteLine(System.Text.Encoding.UTF8.GetString(buffer.ToArray()));
        return 0;
    }

    /// <summary>Envuelve la fuente real y anota cuánto tarda cada lectura de sensores.</summary>
    private sealed class TimedSensorSource : ISensorSource
    {
        private readonly ISensorSource _inner;

        public TimedSensorSource(ISensorSource inner) => _inner = inner;

        public double LastReadMs { get; private set; }

        public SensorSnapshot Read()
        {
            var watch = System.Diagnostics.Stopwatch.StartNew();
            try
            {
                return _inner.Read();
            }
            finally
            {
                watch.Stop();
                LastReadMs = watch.Elapsed.TotalMilliseconds;
            }
        }
    }

    private static async Task<int> TopAsync(string[] flags)
    {
        var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "20", out var parsed)
            ? Math.Clamp(parsed, 5, 600)
            : 20;
        var asJson = HasFlag(flags, "--json");

        var sensor = new BackgroundLoadSensor();
        var pressure = new PressureSensor();
        pressure.EnsureOpen();                // ~6 s la primera vez; mientras tanto devuelve "sin muestra"
        var rules = LoadConfig().ToRuleSet();
        var samples = new List<IReadOnlyList<ProcessLoad>>();
        var queues = new List<double>();
        var dpcs = new List<double>();

        // La primera lectura de los contadores formateados suele venir en cero: se descarta.
        sensor.Read();
        var startedAt = DateTimeOffset.Now;
        var deadline = startedAt + TimeSpan.FromSeconds(seconds + 1);

        while (DateTimeOffset.Now < deadline)
        {
            await Task.Delay(1000).ConfigureAwait(false);
            samples.Add(sensor.Read());
            var pressureNow = pressure.Current;
            if (pressureNow.QueueLength is double queueNow) queues.Add(queueNow);
            if (pressureNow.DpcPercent is double dpcNow) dpcs.Add(dpcNow);
        }

        var elapsed = DateTimeOffset.Now - startedAt;
        var aggregated = LoadAggregator.Aggregate(samples);
        var cpuTotal = samples.Select(sample => sample.Sum(load => load.CpuPercent)).ToArray();
        var peak = cpuTotal.Length == 0 ? 0 : cpuTotal.Max();
        var mean = cpuTotal.Length == 0 ? 0 : cpuTotal.Average();
        var sortedQueue = queues.OrderBy(value => value).ToArray();
        var queueP95 = sortedQueue.Length == 0 ? 0 : sortedQueue[Math.Min(sortedQueue.Length - 1, (int)Math.Floor(sortedQueue.Length * 0.95))];
        var sortedDpc = dpcs.OrderBy(value => value).ToArray();
        var dpcP95 = sortedDpc.Length == 0 ? 0 : sortedDpc[Math.Min(sortedDpc.Length - 1, (int)Math.Floor(sortedDpc.Length * 0.95))];

        if (asJson)
        {
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                seconds = Math.Round(elapsed.TotalSeconds, 1),
                samples = samples.Count,
                cpuMeanPercent = Math.Round(mean, 1),
                cpuPeakPercent = Math.Round(peak, 1),
                queueP95 = Math.Round(queueP95, 1),
                dpcP95Percent = Math.Round(dpcP95, 1),
                processes = aggregated.Take(20).Select(load => new
                {
                    name = load.Name,
                    category = CategoryOf(load.Name),
                    rule = rules.Resolve(load.Name).ToString().ToLowerInvariant(),
                    cpuPercent = Math.Round(load.CpuPercent, 1),
                    ioMegabytesPerSecond = Math.Round(load.IoBytesPerSec / 1048576.0, 2),
                    workingSetMegabytes = (long)(load.WorkingSetBytes / 1048576)
                })
            }, JsonOptions));
            return 0;
        }

        Console.WriteLine($"Aura top · {elapsed.TotalSeconds:0} s · {samples.Count} muestras · {Environment.ProcessorCount} núcleos");
        Console.WriteLine($"CPU media {mean:0.0} % · pico {peak:0.0} % · cola de CPU p95 {queueP95:0.0} hilos · DPC p95 {dpcP95:0.0} %");
        Console.WriteLine();

        var header = $"{"Proceso",-22}{"Categoría",-14}{"Regla",-8}{"CPU %",7}{"IO MB/s",10}{"RAM MB",8}";
        Console.WriteLine(header);

        foreach (var load in aggregated.Take(12))
        {
            var name = load.Name.Length > 21 ? load.Name[..21] : load.Name;
            var rule = rules.Resolve(load.Name).ToString().ToLowerInvariant();
            Console.WriteLine(
                $"{name,-22}{CategoryOf(load.Name),-14}{rule,-8}{load.CpuPercent,7:0.0}" +
                $"{load.IoBytesPerSec / 1048576.0,10:0.00}{load.WorkingSetBytes / 1048576.0,8:0}");
        }

        Console.WriteLine();
        var verdict = queueP95 >= 4
            ? "Cola alta: hay hilos esperando turno; aquí es donde se siente el tirón."
            : "Cola baja: la carga está repartida y no debería notarse.";
        Console.WriteLine(verdict);

        return 0;
    }

    /// <summary>
    /// Comando interno del banco de fluidez: 30 ms de trabajo por cada 20 ms de descanso.
    /// Se apaga solo si el proceso padre desaparece, para no dejar núcleos girando.
    /// </summary>
    private static int Burn(string[] flags)
    {
        var parent = int.TryParse(flags.LastOrDefault(), out var pid) ? pid : 0;
        var parentCheck = System.Diagnostics.Stopwatch.StartNew();

        while (true)
        {
            var work = System.Diagnostics.Stopwatch.StartNew();
            while (work.ElapsedMilliseconds < 30) { }
            Thread.Sleep(20);

            if (parentCheck.ElapsedMilliseconds > 5000)
            {
                parentCheck.Restart();
                if (parent > 0)
                {
                    try { _ = System.Diagnostics.Process.GetProcessById(parent); }
                    catch (ArgumentException) { return 0; }
                }
            }
        }
    }

    /// <summary>Categoría legible para el informe de carga. No decide nada: solo describe.</summary>
    private static string CategoryOf(string name)
    {
        var n = name.ToLowerInvariant();

        if (n is "system" or "registry" or "memory compression" or "svchost" or "dwm" or "csrss"
            or "lsass" or "services" or "wininit" or "winlogon" or "smss" or "fontdrvhost")
            return "sistema";

        if (n is "windowsterminal" or "windows terminal" or "wt" or "conhost" or "powershell" or "pwsh"
            or "cmd" or "bash" or "wsl" or "wslhost" or "ssh" or "mintty" or "wezterm" or "alacritty")
            return "terminal";

        if (n is "zed" or "code" or "devenv" or "cursor" or "qoder" or "antigravity" or "windsurf" or "kilo")
            return "editor";

        if (n is "searchindexer" or "searchprotocolhost" or "searchfilterhost" or "compattelrunner")
            return "indexador";

        if (n.StartsWith("googleupdate") || n.StartsWith("microsoftedgeupdate")
            || n is "usoclient" or "tiworker" or "trustedinstaller" or "wuauclt" or "setup")
            return "actualizador";

        if (n is "onedrive" or "dropbox" or "googledrivefs" or "filecoauth")
            return "sincronización";

        if (n is "spotify" or "vlc" or "wmplayer" or "video.ui" or "music.ui")
            return "multimedia";

        if (n.Contains("chrome") || n.Contains("msedge") || n.Contains("firefox") || n is "brave" or "opera")
            return "navegador";

        if (n is "msmpeng" or "nissrv" or "securityhealthservice" or "mpdefendercoreservice")
            return "seguridad";

        if (n.StartsWith("opencode") || n.StartsWith("codex") || n.StartsWith("hermes")
            || n.StartsWith("traycer") || n.StartsWith("minimax") || n.StartsWith("agnes")
            || n.StartsWith("kiro") || n.StartsWith("claude") || n.StartsWith("antigravity")
            || n is "node" or "python" or "pythonw" or "ollama" or "ollama_llama_server"
            or "docker" or "dockerd" or "bun" or "deno")
            return "agente IA";

        return "otro";
    }
    private static async Task<int> BenchAsync(string[] flags)
    {
        if (flags.Length == 0) return Usage("bench cpu|disk|battery|latency|fluidity|compare");
        var kind = flags[0].ToLowerInvariant();
        var label = ValueOf(flags, "--label") ?? kind;
        var store = new BenchStore();

        if (kind == "cpu")
        {
            if (!RequireElevation(required: false)) { }
            var single = CpuBenchmark.HashThroughputMbps(megabytes: 48, threads: 1);
            var multi = CpuBenchmark.HashThroughputMbps(megabytes: 96, threads: Math.Max(2, Environment.ProcessorCount));
            var report = new BenchReport(label, DateTimeOffset.Now, multi, single, null, null, null, null);
            var path = await store.SaveAsync(report, CancellationToken.None);
            Console.WriteLine($"CPU mono-hilo: {single:0.0} MB/s · multi-hilo: {multi:0.0} MB/s");
            Console.WriteLine($"Informe: {path}");
            return 0;
        }

        if (kind == "disk")
        {
            var result = DiskBenchmark.Run(Path.Combine(Path.GetTempPath(), "aura-bench"));
            if (result is null)
            {
                Console.Error.WriteLine("Se omitió el benchmark de disco: menos de 5 GB libres.");
                return 4;
            }

            var report = new BenchReport(label, DateTimeOffset.Now, null, null, result.WriteMbps, result.ReadMbps, null, null);
            var path = await store.SaveAsync(report, CancellationToken.None);
            Console.WriteLine($"Disco escritura: {result.WriteMbps:0.0} MB/s · lectura: {result.ReadMbps:0.0} MB/s");
            Console.WriteLine($"Informe: {path}");
            return 0;
        }

        if (kind == "battery")
        {
            var minutes = int.TryParse(ValueOf(flags, "--minutes") ?? "15", out var parsed) ? Math.Clamp(parsed, 1, 240) : 15;
            var sensors = new SystemSensorSource();
            var start = sensors.Read();
            if (start.Source != PowerSource.Battery)
            {
                Console.Error.WriteLine("Desenchufa el equipo para medir batería real.");
                return 5;
            }

            var load = double.TryParse(ValueOf(flags, "--load") ?? "0", out var parsedLoad) ? Math.Clamp(parsedLoad, 0, 100) : 0;
            Console.WriteLine($"Midiendo {minutes} min en batería (carga sintética {load:0}% de un núcleo)…");

            var measurement = await BatteryBenchmark.MeasureAsync(
                TimeSpan.FromMinutes(minutes), TimeSpan.FromSeconds(5), load, CancellationToken.None);

            if (measurement is null)
            {
                Console.Error.WriteLine("No se pudo leer la capacidad de la batería; medición cancelada.");
                return 6;
            }

            var hours = BatteryBenchmark.ProjectHours(measurement.Watts);
            var report = new BenchReport(
                label, DateTimeOffset.Now, null, null, null, null,
                measurement.Watts, hours, start.BrightnessPercent, measurement.EnergyWh,
                measurement.SlopeWatts, measurement.SlopeStdError, measurement.RSquared);
            var path = await store.SaveAsync(report, CancellationToken.None);
            Console.WriteLine($"Brillo durante la prueba: {(start.BrightnessPercent >= 0 ? start.BrightnessPercent + "%" : "desconocido")}");
            Console.WriteLine($"Energía: {measurement.EnergyWh:0.000} Wh en {measurement.Duration.TotalMinutes:0.0} min ({measurement.Samples} muestras)");
            Console.WriteLine($"Regresión: {measurement.SlopeWatts:0.00} ± {measurement.SlopeStdError:0.00} W (R² {measurement.RSquared:0.000})");
            Console.WriteLine($"Consumo medio (extremos): {measurement.Watts:0.00} W · proyección: {hours:0.0} h");
            Console.WriteLine($"Informe: {path}");
            return 0;
        }

        if (kind == "fluidity")
        {
            var workers = int.TryParse(ValueOf(flags, "--workers") ?? "16", out var parsedWorkers)
                ? Math.Clamp(parsedWorkers, 1, Environment.ProcessorCount * 3)
                : 16;
            var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "40", out var parsedSeconds)
                ? Math.Clamp(parsedSeconds, 5, 120)
                : 40;
            var asJson = HasFlag(flags, "--json");

            var sensors = new SystemSensorSource();
            var source = sensors.Read().Source;
            if (source != PowerSource.Battery)
                Console.Error.WriteLine("Aviso: enchufado. Los vatios no se podrán comparar; la latencia sí.");

            Console.WriteLine($"Banco de fluidez · {workers} procesos de carga · ventanas de {seconds} s · fases libres y domesticadas alternas");
            Console.WriteLine();

            var results = await FluidityBench.RunAsync(
                workers, TimeSpan.FromSeconds(seconds),
                line => Console.WriteLine("  " + line), CancellationToken.None);

            if (asJson)
            {
                Console.WriteLine(JsonSerializer.Serialize(new
                {
                    workers,
                    seconds,
                    source = source.ToString(),
                    phases = results.Select(r => new
                    {
                        phase = r.Phase,
                        throttled = r.Throttled,
                        meanW = r.MeanWatts,
                        wattSamples = r.WattSamples,
                        p50Ms = r.P50Ms,
                        p95Ms = r.P95Ms,
                        p99Ms = r.P99Ms,
                        stutterPercent = r.StutterPercent,
                        queueMean = r.QueueMean,
                        queueP95 = r.QueueP95,
                        dpcMeanPercent = r.DpcMeanPercent,
                        loadCores = r.LoadCores,
                        capacityWatts = r.CapacityWatts
                    })
                }, JsonOptions));
                return 0;
            }

            Console.WriteLine();
            Console.WriteLine("W = energía integrada por capacidad restante (mWh); si no hay delta, tasa del driver.");
            var header = $"{"Fase",-14}{"W",8}{"p50",8}{"p95",8}{"p99",8}{"tirones",9}{"cola p95",10}{"carga",8}";
            Console.WriteLine(header);
            foreach (var r in results)
            {
                Console.WriteLine(
                    $"{r.Phase,-14}{((r.CapacityWatts ?? r.MeanWatts) is double w ? w.ToString("0.00") : "—"),8}" +
                    $"{r.P50Ms,8:0.0}{r.P95Ms,8:0.0}{r.P99Ms,8:0.0}{r.StutterPercent,8:0.0}%{r.QueueP95,10:0.0}{r.LoadCores,8:0.0}");
            }

            var (deltaWatts, deltaP95, pairs) = FluidityBench.Compare(results);
            Console.WriteLine();
            if (pairs == 0)
            {
                Console.WriteLine("Sin parejas válidas: no hay veredicto.");
                return 0;
            }

            Console.WriteLine($"Delta domesticado − libre ({pairs} pareja{(pairs == 1 ? "" : "s")}): " +
                              $"{(deltaWatts is double dw ? $"{dw:+0.00;-0.00;0.00} W" : "sin vatios")} · " +
                              $"p95 {deltaP95:+0.0;-0.0;0.0} ms");
            return 0;
        }

        if (kind == "latency")
        {
            var workers = int.TryParse(ValueOf(flags, "--workers") ?? "16", out var parsedWorkers)
                ? Math.Clamp(parsedWorkers, 1, Environment.ProcessorCount * 3)
                : 16;
            var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "30", out var parsedSeconds)
                ? Math.Clamp(parsedSeconds, 5, 120)
                : 30;
            var starts = int.TryParse(ValueOf(flags, "--starts") ?? "5", out var parsedStarts)
                ? Math.Clamp(parsedStarts, 0, 20)
                : 5;
            var asJson = HasFlag(flags, "--json");
            var boost = (ValueOf(flags, "--priority") ?? "high").ToLowerInvariant() switch
            {
                "above" or "sobre-normal" => LatencyBoost.AboveNormal,
                _ => LatencyBoost.High
            };
            var boostLabel = LatencyBoostLabels.Of(boost);

            var source = new SystemSensorSource().Read().Source;
            if (source != PowerSource.Ac)
                Console.Error.WriteLine("Aviso: en batería el overlay no es el modo ultrafluido; la latencia se mide igual.");

            SpawnGateResult? gate = null;
            if (starts > 0)
            {
                Console.WriteLine($"Puerta de arranque · {starts} lanzamientos del ejecutable (comando version)…");
                gate = await LatencyBench.MeasureSpawnAsync(starts, CancellationToken.None);
                if (gate is null) Console.WriteLine("  Sin dato: no se pudo lanzar el hijo.");
                else Console.WriteLine($"  Mediana {gate.MedianMs:0} ms · peor {gate.WorstMs:0} ms ({gate.Completed}/{gate.Requested})");
                Console.WriteLine();
            }

            Console.WriteLine($"Banco de latencia · {workers} procesos de carga · ventanas de {seconds} s · prioridad normal y {boostLabel} alternas");
            Console.WriteLine();
            var results = await LatencyBench.RunAsync(
                workers, TimeSpan.FromSeconds(seconds), boost,
                line => Console.WriteLine("  " + line), CancellationToken.None);

            var (improvement, loadDelta, pairs) = LatencyBench.Compare(results);

            if (asJson)
            {
                Console.WriteLine(JsonSerializer.Serialize(new
                {
                    workers,
                    seconds,
                    source = source.ToString(),
                    spawn = gate,
                    boost = boostLabel,
                    phases = results,
                    p95ImprovementPercent = improvement,
                    loadDeltaCores = loadDelta,
                    accepted = LatencyBench.Accept(improvement, loadDelta)
                }, JsonOptions));
                return 0;
            }

            Console.WriteLine();
            var header = $"{"Fase",-10}{"prio",8}{"p50",8}{"p95",8}{"p99",8}{"tirones",9}{"cola",8}{"carga",8}";
            Console.WriteLine(header);
            foreach (var r in results)
            {
                Console.WriteLine(
                    $"{r.Phase,-10}{r.Priority,8}{r.P50Ms,8:0.0}{r.P95Ms,8:0.0}{r.P99Ms,8:0.0}" +
                    $"{r.StutterPercent,8:0.0}%{r.QueueMean,8:0.0}{r.LoadCores,8:0.0}");
            }

            Console.WriteLine();
            if (pairs == 0)
            {
                Console.WriteLine("Sin parejas válidas: no hay veredicto.");
                return 0;
            }

            Console.WriteLine($"Delta prioridad {boostLabel} − normal ({pairs} pareja{(pairs == 1 ? "" : "s")}): " +
                              $"p95 {improvement:+0.0;-0.0;0.0} % · carga del fondo {loadDelta:+0.00;-0.00;0.00} núcleos");
            Console.WriteLine(LatencyBench.Accept(improvement, loadDelta)
                ? $"Veredicto: la palanca supera el {LatencyBench.AcceptancePercent:0} % y no frena el fondo → candidata aceptada."
                : $"Veredicto: no alcanza el {LatencyBench.AcceptancePercent:0} % de mejora con el fondo intacto → se descarta.");
            return 0;
        }

        if (kind == "compare")
        {
            if (flags.Length < 3) return Usage("bench compare <baseline.json> <tuned.json>");
            var before = await store.LoadAsync(flags[1], CancellationToken.None);
            var after = await store.LoadAsync(flags[2], CancellationToken.None);

            Console.WriteLine($"CPU multi:  {before.CpuMultiMbps:0.0} → {after.CpuMultiMbps:0.0} MB/s ({FormatDelta(BenchReport.Delta(before.CpuMultiMbps, after.CpuMultiMbps))})");
            Console.WriteLine($"CPU single: {before.CpuSingleMbps:0.0} → {after.CpuSingleMbps:0.0} MB/s ({FormatDelta(BenchReport.Delta(before.CpuSingleMbps, after.CpuSingleMbps))})");
            Console.WriteLine($"Disco W:    {before.DiskWriteMbps:0.0} → {after.DiskWriteMbps:0.0} MB/s ({FormatDelta(BenchReport.Delta(before.DiskWriteMbps, after.DiskWriteMbps))})");
            Console.WriteLine($"Disco R:    {before.DiskReadMbps:0.0} → {after.DiskReadMbps:0.0} MB/s ({FormatDelta(BenchReport.Delta(before.DiskReadMbps, after.DiskReadMbps))})");
            Console.WriteLine($"Batería:    {before.BatteryWatts:0.00} → {after.BatteryWatts:0.00} W ({FormatDelta(BenchReport.Delta(before.BatteryWatts, after.BatteryWatts))})");
            return 0;
        }

        return Usage("bench cpu|disk|battery|latency|fluidity|compare");
    }

    private static async Task<int> InstallAsync(string[] flags)
    {
        var dryRun = HasFlag(flags, "--dry-run");
        if (!dryRun && !RequireElevation()) return 3;

        var journal = new FileJournal();
        var config = LoadConfig();
        var source = Environment.ProcessPath ?? throw new InvalidOperationException("No se pudo resolver la ruta del ejecutable.");

        if (dryRun)
        {
            var dryPlans = new DryRunPowerPlanService(new PowerPlanService(), journal);
            var dryActuator = new DryRunActuator();
            var drySnapshots = new SnapshotService(dryPlans, dryActuator, new JsonSnapshotStore(), journal, new SystemClock());
            var dryInstaller = new Installer(dryPlans, drySnapshots, new TaskService(), journal, config);
            await dryInstaller.InstallAsync(source, dryRun: true, CancellationToken.None);
            return 0;
        }

        var plans = new PowerPlanService();
        var actuator = new CompositeActuator(new PowerOverlayActuator(), new BrightnessActuator(), new EcoQosActuator());
        var snapshots = new SnapshotService(plans, actuator, new JsonSnapshotStore(), journal, new SystemClock());
        var installer = new Installer(plans, snapshots, new TaskService(), journal, config);
        await installer.InstallAsync(source, dryRun: false, CancellationToken.None);
        return 0;
    }

    private static async Task<int> UninstallAsync(string[] flags)
    {
        var dryRun = HasFlag(flags, "--dry-run");
        if (!dryRun && !RequireElevation()) return 3;

        var journal = new FileJournal();
        var config = LoadConfig();
        var plans = new PowerPlanService();
        var actuator = new CompositeActuator(new PowerOverlayActuator(), new BrightnessActuator(), new EcoQosActuator());
        var snapshots = new SnapshotService(plans, actuator, new JsonSnapshotStore(), journal, new SystemClock());
        var installer = new Installer(plans, snapshots, new TaskService(), journal, config);

        await installer.UninstallAsync(dryRun, CancellationToken.None);
        return 0;
    }

    private static int Config(string[] flags)
    {
        var config = LoadConfig();
        Console.WriteLine(JsonSerializer.Serialize(config, JsonOptions));
        return 0;
    }

    private static int PipeTest()
    {
        try
        {
            using var server = AuraIpcServer.CreateServer();
            Console.WriteLine("pipe creado ok: " + AuraIpc.PipeName);
            return 0;
        }
        catch (Exception ex)
        {
            Console.WriteLine(ex.GetType().FullName + ": " + ex.Message);
            return 1;
        }
    }

    /// <summary>
    /// Corpus de paridad. <c>--seconds N --out ruta</c> graba sensores + decisión con DryRun
    /// (nunca aplica, no toma mutex ni abre el pipe). <c>--from ruta --verify</c> recalcula las
    /// decisiones con los sensores y el reloj grabados y compara campo a campo.
    /// </summary>
    private static async Task<int> CorpusAsync(string[] flags)
    {
        var from = ValueOf(flags, "--from");
        if (from is not null)
        {
            var derive = ValueOf(flags, "--derive");
            if (derive is not null)
            {
                var usage = "corpus --from <ruta> --derive battery|ac [--battery <n>] [--idle <seg>] [--thermal] --out <ruta>";
                var derivedOutPath = ValueOf(flags, "--out");
                if (derivedOutPath is null) return Usage("corpus --from <ruta> --derive battery|ac [--battery <n>] [--idle <seg>] [--thermal] --out <ruta>");

                if (!Enum.TryParse<PowerSource>(derive, ignoreCase: true, out var target))
                    return Usage(usage);

                var battery = ValueOf(flags, "--battery");
                int? batteryPercent = null;
                if (battery is not null)
                {
                    if (!int.TryParse(battery, out var batteryValue) || batteryValue is < 0 or > 100)
                        return Usage(usage);
                    batteryPercent = batteryValue;
                }

                var idle = ValueOf(flags, "--idle");
                double? idleSeconds = null;
                if (idle is not null)
                {
                    if (!double.TryParse(idle, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var idleValue)
                        || idleValue < 0)
                        return Usage(usage);
                    idleSeconds = idleValue;
                }

                var thermal = HasFlag(flags, "--thermal");

                var options = new CorpusDeriver.DeriveOptions
                {
                    BatteryPercent = batteryPercent,
                    IdleSeconds = idleSeconds,
                    Thermal = thermal
                };

                var corpus = CorpusFormat.Load(from);
                var note = $"Derivado de {Path.GetFileName(from)} a {target}";
                var (derivedHeader, derivedSamples) = CorpusDeriver.Derive(corpus, target, note, options);
                CorpusFormat.Save(derivedOutPath, derivedHeader, derivedSamples);

                Console.WriteLine($"Aura corpus · {derivedSamples.Count} muestras derivadas a {target}");
                Console.WriteLine($"  archivo: {derivedOutPath}");
                return 0;
            }

            if (!HasFlag(flags, "--verify")) return Usage("corpus --from <ruta> --verify | corpus --from <ruta> --derive battery|ac --out <ruta>");

            var verification = await CorpusVerifier.VerifyAsync(from);
            if (HasFlag(flags, "--json"))
                Console.WriteLine(JsonSerializer.Serialize(verification, JsonOptions));
            else
                PrintVerification(verification);

            return verification.Passed ? 0 : 1;
        }

        var outPath = ValueOf(flags, "--out");
        if (outPath is null) return Usage("corpus --seconds <n> --out <ruta> | corpus --from <ruta> --verify");

        var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "600", out var parsedSeconds)
            ? Math.Clamp(parsedSeconds, 1, 7200)
            : 600;
        var hz = int.TryParse(ValueOf(flags, "--hz") ?? "1", out var parsedHz)
            ? Math.Clamp(parsedHz, 1, 10)
            : 1;

        var config = LoadConfig();
        var recorder = new CorpusRecorder(config, new SystemSensorSource(), new SystemClock(), ProductInfo.Name, ProductInfo.Version);

        using var cancellation = new CancellationTokenSource();
        Console.CancelKeyPress += (_, eventArgs) =>
        {
            eventArgs.Cancel = true;
            cancellation.Cancel();
        };

        Console.WriteLine($"Aura corpus · {seconds} s a {hz} Hz · DryRun (no se aplica nada al sistema)");
        var report = await recorder.RunAsync(outPath, seconds, hz, cancellation.Token);
        PrintRun(report);
        return 0;
    }

    private static void PrintRun(CorpusRunReport report)
    {
        var sources = report.Sources.Count == 0
            ? "sin muestras"
            : string.Join(" · ", report.Sources.Select(entry => $"{entry.Value} en {entry.Key}"));

        Console.WriteLine($"  muestras:  {report.Samples}");
        Console.WriteLine($"  fuente:    {sources}");
        Console.WriteLine($"  archivo:   {report.Path} ({CorpusFormat.Format(report.Bytes / 1024.0)} KB)");
        Console.WriteLine($"  sha256:    {report.Sha256}");
        Console.WriteLine(
            $"  coste:     {CorpusFormat.Format(report.CpuSeconds)} s de CPU en " +
            $"{CorpusFormat.Format(report.WallSeconds)} s de reloj → " +
            $"{CorpusFormat.Format(report.CpuPercentOfCore)} % de un núcleo · " +
            $"{CorpusFormat.Format(report.CpuPercentOfMachine)} % del equipo " +
            $"({report.ActiveProcessors} hilos)");
        var breakdown = report.Breakdown;
        var phases = breakdown.SensorSeconds + breakdown.ContextSeconds + breakdown.TickSeconds + breakdown.OtherSeconds;
        Console.WriteLine(
            $"  desglose:  sensores {CorpusFormat.Format(breakdown.SensorSeconds)} s · " +
            $"contexto {CorpusFormat.Format(breakdown.ContextSeconds)} s · " +
            $"decisión {CorpusFormat.Format(breakdown.TickSeconds)} s · " +
            $"bucle y segundo plano {CorpusFormat.Format(breakdown.OtherSeconds)} s · " +
            $"arranque {CorpusFormat.Format(Math.Max(0, report.CpuSeconds - phases))} s");
        Console.WriteLine(
            $"  por muestra: {CorpusFormat.Format(report.CpuSeconds * 1000.0 / Math.Max(1, report.Samples))} ms de CPU " +
            $"({CorpusFormat.Format(breakdown.SensorSeconds * 1000.0 / Math.Max(1, report.Samples))} ms de sensores, " +
            $"{CorpusFormat.Format(report.WallSeconds * 1000.0 / Math.Max(1, report.Samples))} ms de reloj)");
        Console.WriteLine("  cambios en el sistema: ninguno (DryRunActuator, sin mutex y sin pipe)");
    }

    private static void PrintVerification(CorpusVerification verification)
    {
        Console.WriteLine($"Aura corpus verify · {verification.Path}");
        Console.WriteLine(
            $"  versión {verification.Version} · {verification.Samples} muestras · config {verification.ConfigHash}" +
            (verification.ConfigIntact ? " (íntegra)" : " (NO coincide con la configuración incrustada)"));
        Console.WriteLine($"  campos comparados: {verification.FieldsCompared} · desaciertos: {verification.TotalMismatches}");

        foreach (var field in verification.Fields)
            Console.WriteLine(
                $"    {field.Field,-20} {field.Compared - field.Mismatches,6}/{field.Compared,-6} " +
                (field.Mismatches == 0 ? "ok" : $"{field.Mismatches} desaciertos"));

        if (verification.FirstMismatch is CorpusMismatch mismatch)
        {
            Console.WriteLine();
            Console.WriteLine(
                $"  PRIMER DESACIERTO · muestra {mismatch.Index} · " +
                mismatch.At.ToString("yyyy-MM-dd'T'HH:mm:ss.fffzzz", CultureInfo.InvariantCulture));
            Console.WriteLine($"    {mismatch.Field}: grabado='{mismatch.Expected}' recalculado='{mismatch.Actual}'");
            return;
        }

        Console.WriteLine();
        Console.WriteLine(verification.ConfigIntact
            ? "  Sin desaciertos: la decisión es función pura de sensores + reloj."
            : "  Sin desaciertos de decisión, pero la configuración incrustada no coincide con su hash.");
    }

    private static int PrintVersion()
    {
        Console.WriteLine($"{ProductInfo.Name} {ProductInfo.Version} · {ProductInfo.Description}");
        return 0;
    }

    private static (AuraConfig Config, IJournal Journal, IPowerPlanService Plans, IActuator Actuator, ISensorSource Sensors, IEcoQosCoordinator Eco) Build(bool dryRun)
    {
        var config = LoadConfig();
        var journal = new FileJournal();
        IPowerPlanService plans = new PowerPlanService();

        IActuator actuator = dryRun
            ? new DryRunActuator()
            : new CompositeActuator(new PowerOverlayActuator(), new BrightnessActuator(), new EcoQosActuator());

        var sensors = new SystemSensorSource();
        IEcoQosCoordinator eco = dryRun
            ? new NoopEcoQosCoordinator()
            : new EcoQosCoordinator(actuator, new ProcessCatalog(), config.ToRuleSet(), new BackgroundModeActuator());

        return (config, journal, plans, actuator, sensors, eco);
    }

    private static AuraConfig LoadConfig()
    {
        var path = Path.Combine(StoragePaths.DataDirectory, "config.json");
        if (!File.Exists(path)) return new AuraConfig();

        var config = JsonSerializer.Deserialize<AuraConfig>(File.ReadAllText(path)) ?? new AuraConfig();
        config.Validate();
        return config;
    }

    private static bool RequireElevation(bool required = true)
    {
        if (IsElevated()) return true;
        if (required) Console.Error.WriteLine("Esta acción requiere una consola elevada (Administrador).");
        return false;
    }

    private static bool IsElevated()
    {
        using var identity = WindowsIdentity.GetCurrent();
        return new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
    }

    private static bool HasFlag(string[] flags, string name) =>
        flags.Any(flag => string.Equals(flag, name, StringComparison.OrdinalIgnoreCase));

    private static string? ValueOf(string[] flags, string name)
    {
        var index = Array.FindIndex(flags, flag => string.Equals(flag, name, StringComparison.OrdinalIgnoreCase));
        return index >= 0 && index + 1 < flags.Length ? flags[index + 1] : null;
    }

    private static string FormatDelta(double? delta) => delta is null ? "sin datos" : $"{delta:+0.0;-0.0;0.0} %";

    private static async Task ReportStandbyAsync(
        StandbyLedger ledger,
        BatteryCapacitySensor capacity,
        ISensorSource sensors,
        IJournal journal,
        CancellationToken ct)
    {
        var now = DateTimeOffset.Now;
        var current = sensors.Read();

        // Fuente autoritativa: el informe de Windows registra los tramos aunque el proceso estuviera
        // congelado, y no le importa que el cargador se haya conectado antes de abrir la tapa.
        var phases = await Task.Run(() => new BatteryReportReader().Read(), ct);
        var episode = BatteryReportReader.LastSleepEpisode(phases);
        if (episode.Count > 0)
        {
            var end = episode[^1].Start + episode[^1].Duration;
            if (now - end < TimeSpan.FromMinutes(15))
            {
                var hours = episode.Sum(phase => phase.Duration.TotalHours);
                var used = episode.Where(phase => phase.DischargeMWh > 0).Sum(phase => phase.DischargeMWh);
                var full = episode[0].FullChargeMWh;
                var percent = full > 0 ? 100.0 * used / full : 0;

                var standby = episode.Where(phase => phase.Kind == "ConnectedStandby").ToArray();
                var suspended = episode.Where(phase => phase.Kind == "Suspend").ToArray();
                var standbyWatts = WattsOf(standby);
                var suspendedWatts = WattsOf(suspended);

                journal.Write(
                    $"Espera medida: {hours:0.0} h · {used} mWh ({percent:0.0} %). " +
                    $"S0 {standby.Sum(phase => phase.Duration.TotalMinutes):0} min a {standbyWatts:0.00} W · " +
                    $"suspendido {suspended.Sum(phase => phase.Duration.TotalHours):0.0} h a {suspendedWatts:0.00} W.");

                try
                {
                    await ledger.AppendDrainAsync(
                        new StandbyDrain(TimeSpan.FromHours(hours), (int)Math.Round(percent),
                            hours > 0 ? percent / hours : 0),
                        ct);
                }
                catch (Exception ex)
                {
                    journal.Write($"No se pudo guardar el historial de espera: {ex.Message}");
                }

                if (current.Source == PowerSource.Battery)
                {
                    await ledger.SaveAsync(
                        new StandbyRecord(now, current.Source, current.BatteryPercent,
                            capacity.ReadRemainingCapacityMwh() ?? 0), ct);
                }

                return;
            }
        }

        // Respaldo: marcador propio, por si el informe no estuviera disponible.
        var previous = await ledger.LoadAsync(ct);
        if (previous is null) return;

        var drain = StandbyLedger.ComputeDrain(
            previous,
            new StandbyRecord(now, current.Source, current.BatteryPercent, capacity.ReadRemainingCapacityMwh() ?? 0));

        if (drain is null) return;

        journal.Write(
            $"Reanudado tras {drain.Asleep.TotalMinutes:0} min: {drain.Percent}% de batería ({drain.PercentPerHour:0.0} %/h en espera).");

        try
        {
            await ledger.AppendDrainAsync(drain, ct);
        }
        catch (Exception ex)
        {
            journal.Write($"No se pudo guardar el historial de espera: {ex.Message}");
        }

        // El marcador se refresca enseguida: sin esto, una segunda suspensión corta recontaría
        // el mismo tramo de batería.
        if (current.Source == PowerSource.Battery)
        {
            await ledger.SaveAsync(
                new StandbyRecord(now, current.Source, current.BatteryPercent, capacity.ReadRemainingCapacityMwh() ?? 0),
                ct);
        }
    }

    private static int Usage(string message)
    {
        Console.Error.WriteLine($"Uso: aura {message}");
        return 64;
    }

    private static int Unknown(string command)
    {
        Console.Error.WriteLine($"Comando desconocido: {command}");
        return Usage("status|top|standby|apply|daemon|restore|bench|corpus|install|uninstall|config");
    }

    private sealed class NoopEcoQosCoordinator : IEcoQosCoordinator
    {
        public Task SyncAsync(bool enable, int foregroundPid, bool underPressure, CancellationToken ct) => Task.CompletedTask;
        public Task ReleaseAllAsync(CancellationToken ct) => Task.CompletedTask;
    }
}