namespace Aura.Core;

public interface IClock
{
    DateTimeOffset Now { get; }
}

public sealed class SystemClock : IClock
{
    public DateTimeOffset Now => DateTimeOffset.Now;
}

public interface ISensorSource
{
    SensorSnapshot Read();
}

public interface IActuator
{
    Task SetOverlayAsync(PowerProfile profile, CancellationToken ct);
    Task SetOverlayGuidAsync(Guid overlayGuid, CancellationToken ct);
    Task SetBrightnessAsync(int percent, CancellationToken ct);
    Task<int?> GetBrightnessAsync(CancellationToken ct);
    Task SetEcoQosAsync(int pid, bool enabled, CancellationToken ct);
    Task<PowerProfile?> GetActualOverlayAsync(CancellationToken ct);
    Task<Guid?> GetActualOverlayGuidAsync(CancellationToken ct);
}

public interface IJournal
{
    void Write(string message);
}

public sealed class NullJournal : IJournal
{
    public void Write(string message) { }
}

public sealed record ProcessInfo(int Pid, string Name);

public interface IProcessCatalog
{
    IReadOnlyList<ProcessInfo> List();
    IReadOnlyList<int> GetProcessTree(int rootPid);
}

public interface IEcoQosCoordinator
{
    Task SyncAsync(bool enable, int foregroundPid, bool underPressure, CancellationToken ct);
    Task ReleaseAllAsync(CancellationToken ct);
}

/// <summary>Modo de fondo de Windows (prioridad de CPU, memoria y E/S reducidas).</summary>
public interface IBackgroundModeActuator
{
    bool TrySet(int pid, bool enabled);
}

/// <summary>Nivel al que se eleva el proceso que tiene el foco. Nunca por encima de lo que ya tenia.</summary>
public enum ForegroundBoostLevel { AboveNormal, High }

/// <summary>
/// Prioridad del proceso en primer plano. Subirla hace que Windows le devuelva el turno antes
/// cuando el fondo satura el procesador; se revierte al cambiar de ventana, al pasar a bateria
/// o al pausar. Nunca se baja la prioridad de nada.
/// </summary>
public interface IForegroundBoost
{
    bool Hold(int pid, ForegroundBoostLevel level);
    bool Release();
}
