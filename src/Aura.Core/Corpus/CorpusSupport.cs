using Aura.Core.Actuators;

namespace Aura.Core.Corpus;

/// <summary>Fuente de sensores fija: el tick decide sobre exactamente la muestra grabada.</summary>
internal sealed class FixedSensorSource : ISensorSource
{
    public SensorSnapshot Snapshot { get; set; } = CorpusSensors.Empty;

    public SensorSnapshot Read() => Snapshot;
}

/// <summary>
/// Reloj congelado. El gobernador lee la hora varias veces por tick; para que la decisión sea
/// reproducible, todas esas lecturas devuelven el mismo instante, que es el que se graba.
/// </summary>
internal sealed class FixedClock : IClock
{
    public DateTimeOffset Now { get; set; } = DateTimeOffset.UnixEpoch;
}

/// <summary>Coordinador inerte: el corpus nunca aplica EcoQoS ni modo de fondo.</summary>
internal sealed class NullEcoQosCoordinator : IEcoQosCoordinator
{
    public static NullEcoQosCoordinator Instance { get; } = new();

    public Task SyncAsync(bool enable, int foregroundPid, bool underPressure, CancellationToken ct) => Task.CompletedTask;

    public Task ReleaseAllAsync(CancellationToken ct) => Task.CompletedTask;
}
