namespace Aura.Core.Health;

/// <summary>
/// Vigila que el bucle siga avanzando. No crea hilos: el daemon llama a <see cref="Pulse"/>
/// en cada vuelta y a <see cref="Evaluate"/> para decidir si conviene reiniciar. Un hilo
/// colgado no puede evaluarse a sí mismo; de ese caso se encarga <c>aura ensure</c> con el latido.
/// </summary>
public sealed class StallWatchdog
{
    private readonly TimeSpan _limit;
    private readonly IClock _clock;
    private DateTimeOffset _lastPulse;

    public StallWatchdog(TimeSpan limit, IClock clock)
    {
        _limit = limit;
        _clock = clock;
        _lastPulse = clock.Now;
    }

    public TimeSpan SinceLastPulse => _clock.Now - _lastPulse;

    public void Pulse() => _lastPulse = _clock.Now;

    public bool Evaluate() => SinceLastPulse > _limit;
}