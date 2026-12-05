using System.Diagnostics;
using System.Runtime.InteropServices;
using Aura.Core.Interop;

namespace Aura.Core.Sensors;

/// <summary>Fuente real de sensores: energía, CPU, foreground, inactividad, brillo y térmica.</summary>
public sealed class SystemSensorSource : ISensorSource
{
    private static readonly TimeSpan BrightnessRefresh = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan ThermalRefresh = TimeSpan.FromSeconds(10);

    private readonly CpuUsageCalculator _cpu = new();
    private readonly BrightnessSensor _brightness = new();
    private readonly BatteryRateSensor _batteryRate = new();
    private readonly ThermalSensor _thermal = new();
    private readonly ThrottleSensor _throttle = new();
    private readonly PressureSensor _pressure = new();
    private readonly Stopwatch _elapsed = Stopwatch.StartNew();
    private readonly int _cores = Math.Max(1, (int)NativeMethods.GetActiveProcessorCount(0));

    private DateTimeOffset _lastRead = DateTimeOffset.MinValue;
    private DateTimeOffset _lastBrightnessRead = DateTimeOffset.MinValue;
    private DateTimeOffset _lastThermalRead = DateTimeOffset.MinValue;
    private int? _cachedBrightness;
    private double? _cachedTemperature;

    private int _foregroundPid;
    private TimeSpan _foregroundCpu;
    private DateTimeOffset _foregroundSampledAt;

    public SensorSnapshot Read()
    {
        var now = DateTimeOffset.Now;
        var elapsed = _lastRead == DateTimeOffset.MinValue ? TimeSpan.Zero : now - _lastRead;
        _lastRead = now;

        var source = PowerSource.Battery;
        var batteryPercent = -1;
        int? dischargeRateMw = null;

        if (NativeMethods.GetSystemPowerStatus(out var status))
        {
            source = PowerStatusMapper.Source(status.ACLineStatus);
            batteryPercent = PowerStatusMapper.Percent(status.BatteryLifePercent);
        }

        ReadBatteryState(ref source, ref batteryPercent, ref dischargeRateMw);

        if (source == PowerSource.Battery && _batteryRate.ReadDischargeRateMw() is int driverRate)
            dischargeRateMw = driverRate;

        var cpuTotal = ReadCpuTotal();
        var foregroundPid = ReadForegroundPid();
        var foregroundCpu = ReadForegroundCpu(foregroundPid, elapsed, now);
        var idleTime = ReadIdleTime();
        var brightness = ReadBrightness(now) ?? -1;
        var temperature = ReadTemperature(now);
        _throttle.RefreshIfStale();
        var throttleReasons = _throttle.Current;

        // Presion del procesador para el FluidityGuard. La cola cuesta ~2,8 ms y el DPC ~0,02 ms;
        // la apertura cara (6 s) ya se hizo en segundo plano al primer uso.
        var pressure = _pressure.Current;

        return new SensorSnapshot(
            source,
            batteryPercent,
            dischargeRateMw,
            cpuTotal,
            foregroundCpu,
            foregroundPid,
            idleTime < TimeSpan.FromSeconds(2),
            idleTime,
            brightness,
            temperature,
            throttleReasons ?? 0,
            throttleReasons is not null,
            pressure.QueueLength,
            pressure.DpcPercent);
    }

    private static void ReadBatteryState(ref PowerSource source, ref int batteryPercent, ref int? dischargeRateMw)
    {
        var size = Marshal.SizeOf<SYSTEM_BATTERY_STATE>();
        var buffer = Marshal.AllocHGlobal(size);
        try
        {
            var rc = NativeMethods.CallNtPowerInformation(
                NativeMethods.SystemBatteryState, IntPtr.Zero, 0, buffer, (uint)size);
            if (rc != 0) return;

            var state = Marshal.PtrToStructure<SYSTEM_BATTERY_STATE>(buffer);
            if (state.AcOnline != 0) source = PowerSource.Ac;
            if (state.Discharging != 0) dischargeRateMw = Math.Abs(state.Rate);
        }
        catch
        {
            // Sin batería expuesta por esta vía.
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    private double ReadCpuTotal()
    {
        if (!NativeMethods.GetSystemTimes(out var idle, out var kernel, out var user)) return 0;
        return _cpu.AddSample(idle.ToUInt64(), kernel.ToUInt64(), user.ToUInt64());
    }

    private static int ReadForegroundPid()
    {
        var window = NativeMethods.GetForegroundWindow();
        if (window == IntPtr.Zero) return 0;
        NativeMethods.GetWindowThreadProcessId(window, out var pid);
        return unchecked((int)pid);
    }

    private double ReadForegroundCpu(int pid, TimeSpan elapsed, DateTimeOffset now)
    {
        if (pid <= 0) return 0;

        try
        {
            using var process = Process.GetProcessById(pid);
            var cpu = process.TotalProcessorTime;

            if (pid != _foregroundPid || _foregroundSampledAt == DateTimeOffset.MinValue)
            {
                _foregroundPid = pid;
                _foregroundCpu = cpu;
                _foregroundSampledAt = now;
                return 0;
            }

            var percent = CpuUsageCalculator.ProcessPercent(_foregroundCpu, cpu, elapsed, _cores);
            _foregroundCpu = cpu;
            _foregroundSampledAt = now;
            return percent;
        }
        catch
        {
            return 0;
        }
    }

    private static TimeSpan ReadIdleTime()
    {
        var info = new LASTINPUTINFO { cbSize = (uint)Marshal.SizeOf<LASTINPUTINFO>() };
        if (!NativeMethods.GetLastInputInfo(ref info)) return TimeSpan.Zero;
        var idleMs = unchecked((uint)Environment.TickCount64 - info.dwTime);
        return TimeSpan.FromMilliseconds(idleMs);
    }

    private int? ReadBrightness(DateTimeOffset now)
    {
        if (_cachedBrightness is not null && now - _lastBrightnessRead < BrightnessRefresh) return _cachedBrightness;
        _lastBrightnessRead = now;
        _cachedBrightness = _brightness.Read();
        return _cachedBrightness;
    }

    private double? ReadTemperature(DateTimeOffset now)
    {
        if (_cachedTemperature is not null && now - _lastThermalRead < ThermalRefresh) return _cachedTemperature;
        _lastThermalRead = now;
        _cachedTemperature = _thermal.ReadCelsius();
        return _cachedTemperature;
    }
}