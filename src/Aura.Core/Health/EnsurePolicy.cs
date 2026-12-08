namespace Aura.Core.Health;

public sealed record EnsureDecision(bool Restart, string Reason);

/// <summary>
/// Decide si el vigilante externo debe levantar el agente. La antigüedad del latido se mide
/// con el contador monótono cuando está disponible: tras una suspensión el reloj de pared salta
/// y un equipo que durmió ocho horas no debe confundirse con un proceso colgado.
/// </summary>
public static class EnsurePolicy
{
    public static EnsureDecision Decide(
        HeartbeatState? heartbeat,
        bool processAlive,
        DateTimeOffset now,
        TimeSpan stale,
        long? tickNow = null)
    {
        if (heartbeat is null)
            return new EnsureDecision(true, "sin latido");

        if (!processAlive)
            return new EnsureDecision(true, $"proceso ausente (último latido {heartbeat.At:HH:mm:ss})");

        var age = Age(heartbeat, now, tickNow);
        return age > stale
            ? new EnsureDecision(true, $"latido viejo: {age.TotalSeconds:0} s sin avanzar (fase {heartbeat.Phase}, iteración {heartbeat.Iteration})")
            : new EnsureDecision(false, $"latido reciente: {age.TotalSeconds:0} s");
    }

    private static TimeSpan Age(HeartbeatState heartbeat, DateTimeOffset now, long? tickNow)
    {
        if (heartbeat.UptimeMs > 0 && tickNow is long tick && tick >= heartbeat.UptimeMs)
            return TimeSpan.FromMilliseconds(tick - heartbeat.UptimeMs);

        return now - heartbeat.At;
    }
}