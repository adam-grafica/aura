namespace Aura.Core;

public sealed record AuraConfig
{
    public int AcBrightness { get; init; } = 90;
    public int DcBrightness { get; init; } = 55;
    public int IdleDimBrightness { get; init; } = 30;
    public TimeSpan IdleDimAfter { get; init; } = TimeSpan.FromMinutes(2);
    public TimeSpan BurstDuration { get; init; } = TimeSpan.FromSeconds(10);
    public TimeSpan BurstCooldown { get; init; } = TimeSpan.FromMinutes(2);
    public int BurstForegroundCpuPercent { get; init; } = 20;
    public int BurstTotalCpuPercent { get; init; } = 50;
    public int BatteryEcoPercent { get; init; } = 25;
    public int BatteryCriticalPercent { get; init; } = 5;
    public double ThermalThrottleC { get; init; } = 90;
    public double ThermalRecoverC { get; init; } = 80;
    public TimeSpan ReconcileEvery { get; init; } = TimeSpan.FromSeconds(60);
    public TimeSpan DriftGrace { get; init; } = TimeSpan.FromSeconds(30);
    public bool EnableEcoQos { get; init; } = true;
    public bool HibernateInStandby { get; init; } = true;
    public TimeSpan HibernateAfter { get; init; } = TimeSpan.FromMinutes(20);

    public void Validate()
    {
        CheckRange(AcBrightness, 0, 100, nameof(AcBrightness));
        CheckRange(DcBrightness, 0, 100, nameof(DcBrightness));
        CheckRange(IdleDimBrightness, 0, 100, nameof(IdleDimBrightness));
        CheckRange(BurstForegroundCpuPercent, 0, 100, nameof(BurstForegroundCpuPercent));
        CheckRange(BurstTotalCpuPercent, 0, 100, nameof(BurstTotalCpuPercent));
        CheckRange(BatteryEcoPercent, 0, 100, nameof(BatteryEcoPercent));
        CheckRange(BatteryCriticalPercent, 0, 100, nameof(BatteryCriticalPercent));
        if (BatteryCriticalPercent >= BatteryEcoPercent)
            throw new ArgumentException("BatteryCriticalPercent debe ser menor que BatteryEcoPercent.");
        if (ThermalThrottleC <= 0 || ThermalRecoverC <= 0)
            throw new ArgumentOutOfRangeException(nameof(ThermalThrottleC), "Los umbrales térmicos deben ser positivos.");
        if (ThermalRecoverC >= ThermalThrottleC)
            throw new ArgumentException("ThermalRecoverC debe ser menor que ThermalThrottleC.");
        if (IdleDimAfter <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(IdleDimAfter));
        if (BurstDuration <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(BurstDuration));
        if (BurstCooldown < TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(BurstCooldown));
        if (ReconcileEvery <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(ReconcileEvery));
        if (DriftGrace < TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(DriftGrace));
        if (HibernateAfter <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(HibernateAfter));
    }

    private static void CheckRange(int value, int min, int max, string name)
    {
        if (value < min || value > max)
            throw new ArgumentOutOfRangeException(name, value, $"Debe estar entre {min} y {max}.");
    }
}