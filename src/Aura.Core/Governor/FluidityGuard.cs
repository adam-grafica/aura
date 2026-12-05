using Aura.Core.Sensors;

namespace Aura.Core.Governance;

public enum FluidityLevel
{
    Calm = 0,
    Elevated = 1,
    Critical = 2
}

/// <summary>Umbrales del guard. Separados para poder ajustarlos desde config.json sin recompilar.</summary>
public sealed record FluidityThresholds
{
    public double ElevatedQueueLength { get; init; } = 4;
    public double CriticalQueueLength { get; init; } = 8;
    public double ElevatedDpcPercent { get; init; } = 5;
    public double CriticalDpcPercent { get; init; } = 12;

    /// <summary>Por debajo de esto se considera normalizado.</summary>
    public double ReleaseQueueLength { get; init; } = 2;
    public double ReleaseDpcPercent { get; init; } = 2;

    /// <summary>Presion sostenida necesaria para escalar. Un pico de un tick no cuenta.</summary>
    public TimeSpan EnterDwell { get; init; } = TimeSpan.FromSeconds(3);

    /// <summary>Calma sostenida necesaria para soltar. Evita alternar en cada hueco.</summary>
    public TimeSpan ReleaseDwell { get; init; } = TimeSpan.FromSeconds(15);
}

/// <summary>
/// Detecta cuando el procesador esta tan ocupado que la interfaz deja de responder con fluidez.
///
/// La senal principal es la cola de CPU: cuantos hilos esperan turno. Con 4 hilos de cola un
/// equipo de 8 hilos ya reparte mal el tiempo; con 8, la entrada del usuario llega tarde. El
/// porcentaje de DPC se suma porque mide el tiempo robado por drivers e interrupciones, que es
/// justo lo que produce tirones aunque la CPU no este al 100 %.
///
/// Es una maquina de estados pura, sin reloj propio: recibe la hora y las muestras. Asi se puede
/// probar sin esperar minutos reales.
/// </summary>
public sealed class FluidityGuard
{
    private readonly FluidityThresholds _thresholds;

    private DateTimeOffset? _pendingSince;

    public FluidityGuard(FluidityThresholds? thresholds = null)
        => _thresholds = thresholds ?? new FluidityThresholds();

    public FluidityLevel Level { get; private set; } = FluidityLevel.Calm;

    public FluidityLevel Update(PressureSample sample, DateTimeOffset now)
    {
        // Sin dato no se actua: fail-open. Nunca se limita por una suposicion.
        if (!sample.Known) return Level;

        var target = Classify(sample);
        if (target is null)
        {
            // Banda de histeresis: ni sube ni baja, simplemente mantiene.
            _pendingSince = null;
            return Level;
        }

        if (target == Level)
        {
            _pendingSince = null;
            return Level;
        }

        _pendingSince ??= now;
        var dwell = target > Level ? _thresholds.EnterDwell : _thresholds.ReleaseDwell;
        if (now - _pendingSince.Value < dwell) return Level;

        Level = target.Value;
        _pendingSince = null;
        return Level;
    }

    /// <summary>Lectura instantánea, sin histéresis. Para mostrar el estado, no para actuar.</summary>
    public static FluidityLevel Classify(double? queueLength, double? dpcPercent, FluidityThresholds thresholds)
    {
        var dpc = dpcPercent ?? 0;

        if ((queueLength is double q1 && q1 >= thresholds.CriticalQueueLength) || dpc >= thresholds.CriticalDpcPercent)
            return FluidityLevel.Critical;

        if ((queueLength is double q2 && q2 >= thresholds.ElevatedQueueLength) || dpc >= thresholds.ElevatedDpcPercent)
            return FluidityLevel.Elevated;

        return FluidityLevel.Calm;
    }

    private FluidityLevel? Classify(in PressureSample sample)
    {
        var instantaneous = Classify(sample.QueueLength, sample.DpcPercent, _thresholds);
        if (instantaneous != FluidityLevel.Calm) return instantaneous;

        // Banda de liberación: entre "normalizado" y el umbral de entrada, no cambia nada.
        var dpc = sample.DpcPercent ?? 0;
        var queueCalm = sample.QueueLength is null || sample.QueueLength < _thresholds.ReleaseQueueLength;
        return queueCalm && dpc < _thresholds.ReleaseDpcPercent ? FluidityLevel.Calm : null;
    }
}