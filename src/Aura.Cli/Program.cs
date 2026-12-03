using System.Security.Principal;
using System.Text.Json;
using Aura.Cli.Logging;
using Aura.Core;
using Aura.Core.Actuators;
using Aura.Core.Bench;
using Aura.Core.EcoQos;
using Aura.Core.Governance;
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

        try
        {
            return command switch
            {
                "status" => await StatusAsync(flags),
                "apply" => await ApplyAsync(flags),
                "daemon" => await DaemonAsync(flags),
                "restore" => await RestoreAsync(flags),
                "top" => await TopAsync(flags),
                "bench" => await BenchAsync(flags),
                "install" => await InstallAsync(flags),
                "uninstall" => await UninstallAsync(flags),
                "config" => Config(flags),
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
            ? $"  Throttling:   {snapshot.ThrottleReasons} (térmico: {(snapshot.ThermalThrottling ? "sí" : "no")})"
            : "  Throttling:   sin muestra (el daemon lo refresca cada 5 min)");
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
        var governor = new Governor(config, sensors, actuator, new SystemClock(), journal, eco);
        var snapshots = new JsonSnapshotStore();
        var standby = new StandbyLedger();
        var capacity = new BatteryCapacitySensor();
        var nextStandbyMark = DateTimeOffset.MinValue;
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

        // Contabilidad de suspensión: si el marcador previo es antiguo, el equipo estuvo dormido.
        if (!dryRun && await standby.LoadAsync(CancellationToken.None) is StandbyRecord previous)
        {
            var resumedAt = DateTimeOffset.Now;
            var resumed = sensors.Read();
            var drain = StandbyLedger.ComputeDrain(
                previous,
                new StandbyRecord(resumedAt, resumed.Source, resumed.BatteryPercent, capacity.ReadRemainingCapacityMwh() ?? 0));

            if (drain is not null)
            {
                journal.Write(
                    $"Reanudado tras {drain.Asleep.TotalMinutes:0} min: {drain.Percent}% de batería ({drain.PercentPerHour:0.0} %/h en espera).");
            }
        }

        var lastTickAt = DateTimeOffset.Now;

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
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (Exception ex)
            {
                journal.Write($"Tick fallido: {ex.Message}");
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

        await eco.ReleaseAllAsync(CancellationToken.None);
        journal.Write("Aura daemon detenido.");
        return 0;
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
    private static async Task<int> TopAsync(string[] flags)
    {
        var seconds = int.TryParse(ValueOf(flags, "--seconds") ?? "20", out var parsed)
            ? Math.Clamp(parsed, 5, 600)
            : 20;
        var asJson = HasFlag(flags, "--json");

        var sensor = new BackgroundLoadSensor();
        var samples = new List<IReadOnlyList<ProcessLoad>>();
        var queues = new List<double>();

        // La primera lectura de los contadores formateados suele venir en cero: se descarta.
        sensor.Read();
        var startedAt = DateTimeOffset.Now;
        var deadline = startedAt + TimeSpan.FromSeconds(seconds + 1);

        while (DateTimeOffset.Now < deadline)
        {
            await Task.Delay(1000).ConfigureAwait(false);
            samples.Add(sensor.Read());
            queues.Add(sensor.ReadProcessorQueueLength());
        }

        var elapsed = DateTimeOffset.Now - startedAt;
        var aggregated = LoadAggregator.Aggregate(samples);
        var cpuTotal = samples.Select(sample => sample.Sum(load => load.CpuPercent)).ToArray();
        var peak = cpuTotal.Length == 0 ? 0 : cpuTotal.Max();
        var mean = cpuTotal.Length == 0 ? 0 : cpuTotal.Average();
        var sortedQueue = queues.OrderBy(value => value).ToArray();
        var queueP95 = sortedQueue.Length == 0 ? 0 : sortedQueue[(int)Math.Floor(sortedQueue.Length * 0.95)];

        if (asJson)
        {
            Console.WriteLine(JsonSerializer.Serialize(new
            {
                seconds = Math.Round(elapsed.TotalSeconds, 1),
                samples = samples.Count,
                cpuMeanPercent = Math.Round(mean, 1),
                cpuPeakPercent = Math.Round(peak, 1),
                queueP95 = Math.Round(queueP95, 1),
                processes = aggregated.Take(20).Select(load => new
                {
                    name = load.Name,
                    cpuPercent = Math.Round(load.CpuPercent, 1),
                    ioMegabytesPerSecond = Math.Round(load.IoBytesPerSec / 1048576.0, 2),
                    workingSetMegabytes = (long)(load.WorkingSetBytes / 1048576)
                })
            }, JsonOptions));
            return 0;
        }

        Console.WriteLine($"Aura top · {elapsed.TotalSeconds:0} s · {samples.Count} muestras · {Environment.ProcessorCount} núcleos");
        Console.WriteLine($"CPU media {mean:0.0} % · pico {peak:0.0} % · cola de CPU p95 {queueP95:0.0} hilos");
        Console.WriteLine();

        var header = $"{"Proceso",-24}{"CPU %",8}{"IO MB/s",10}{"RAM MB",8}";
        Console.WriteLine(header);

        foreach (var load in aggregated.Take(12))
        {
            var name = load.Name.Length > 23 ? load.Name[..23] : load.Name;
            Console.WriteLine($"{name,-24}{load.CpuPercent,8:0.0}{load.IoBytesPerSec / 1048576.0,10:0.00}{load.WorkingSetBytes / 1048576.0,8:0}");
        }

        Console.WriteLine();
        var verdict = queueP95 >= 4
            ? "Cola alta: hay hilos esperando turno; aquí es donde se siente el tirón."
            : "Cola baja: la carga está repartida y no debería notarse.";
        Console.WriteLine(verdict);

        return 0;
    }
    private static async Task<int> BenchAsync(string[] flags)
    {
        if (flags.Length == 0) return Usage("bench cpu|disk|battery|compare");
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

        return Usage("bench cpu|disk|battery|compare");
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

    private static int PrintVersion()
    {
        Console.WriteLine("Aura v0.1.0 · núcleo medible");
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
            : new EcoQosCoordinator(actuator, new ProcessCatalog());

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
        var previous = await ledger.LoadAsync(ct);
        if (previous is null) return;

        var now = DateTimeOffset.Now;
        var current = sensors.Read();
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
        return Usage("status|top|apply|daemon|restore|bench|install|uninstall|config");
    }

    private sealed class NoopEcoQosCoordinator : IEcoQosCoordinator
    {
        public Task SyncAsync(bool enable, int foregroundPid, CancellationToken ct) => Task.CompletedTask;
        public Task ReleaseAllAsync(CancellationToken ct) => Task.CompletedTask;
    }
}