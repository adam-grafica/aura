namespace Aura.Core.Sensors;

/// <summary>Convierte contadores acumulados de GetSystemTimes en porcentaje de uso.</summary>
public sealed class CpuUsageCalculator
{
    private ulong _idle;
    private ulong _kernel;
    private ulong _user;
    private bool _hasSample;

    public double AddSample(ulong idle, ulong kernel, ulong user)
    {
        if (!_hasSample)
        {
            _idle = idle;
            _kernel = kernel;
            _user = user;
            _hasSample = true;
            return 0;
        }

        var idleDelta = idle - _idle;
        var kernelDelta = kernel - _kernel;
        var userDelta = user - _user;
        _idle = idle;
        _kernel = kernel;
        _user = user;

        var total = kernelDelta + userDelta;
        if (total == 0) return 0;

        var busy = total > idleDelta ? total - idleDelta : 0;
        return Math.Clamp(busy * 100.0 / total, 0, 100);
    }

    public static double ProcessPercent(TimeSpan previous, TimeSpan current, TimeSpan elapsed, int cores)
    {
        if (elapsed <= TimeSpan.Zero || cores <= 0) return 0;
        var delta = (current - previous).TotalSeconds;
        if (delta <= 0) return 0;
        return Math.Clamp(delta / (elapsed.TotalSeconds * cores) * 100.0, 0, 100);
    }
}