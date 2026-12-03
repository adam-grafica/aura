using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Aura.Core.Interop;

namespace Aura.Core.Power;

/// <summary>Crea y gobierna un plan propio de Aura. Nunca modifica el plan del usuario.</summary>
public sealed class PowerPlanService : IPowerPlanService
{
    public const string AuraPlanName = "Aura Dynamic";

    private static readonly Regex SchemePattern = new(
        "([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\\s+\\((.*?)\\)",
        RegexOptions.Compiled);

    public Guid GetActiveScheme()
    {
        var rc = NativeMethods.PowerGetActiveScheme(IntPtr.Zero, out var pointer);
        if (rc != 0 || pointer == IntPtr.Zero)
            throw new InvalidOperationException($"PowerGetActiveScheme falló con código {rc}.");

        try
        {
            return Marshal.PtrToStructure<Guid>(pointer);
        }
        finally
        {
            NativeMethods.LocalFree(pointer);
        }
    }

    public async Task<IReadOnlyDictionary<Guid, string>> ListAsync(CancellationToken ct)
    {
        var (exitCode, output) = await RunAsync("/list", ct);
        var result = new Dictionary<Guid, string>();

        if (exitCode != 0) return result;

        foreach (Match match in SchemePattern.Matches(output))
        {
            if (!Guid.TryParse(match.Groups[1].Value, out var guid)) continue;
            result[guid] = match.Groups[2].Value.Trim();
        }

        return result;
    }

    public async Task<bool> ExistsAsync(Guid scheme, CancellationToken ct)
    {
        var schemes = await ListAsync(ct);
        return schemes.ContainsKey(scheme);
    }

    public async Task<Guid> EnsureAuraPlanAsync(CancellationToken ct)
    {
        var schemes = await ListAsync(ct);
        foreach (var pair in schemes)
        {
            if (string.Equals(pair.Value, AuraPlanName, StringComparison.OrdinalIgnoreCase))
                return pair.Key;
        }

        var (exitCode, output) = await RunAsync($"/duplicatescheme {PowerSettingIds.BalancedScheme}", ct);
        var guid = ParseFirstGuid(output);
        if (exitCode != 0 || guid is null)
            throw new InvalidOperationException($"No se pudo duplicar el plan Equilibrado (código {exitCode}).");

        await RunAsync($"/changename {guid} \"{AuraPlanName}\" \"Plan autogestionado por Aura\"", ct);
        return guid.Value;
    }

    public async Task ActivateAsync(Guid scheme, CancellationToken ct)
    {
        var (exitCode, _) = await RunAsync($"/setactive {scheme}", ct);
        if (exitCode != 0)
            throw new InvalidOperationException($"No se pudo activar el plan {scheme} (código {exitCode}).");
    }

    public async Task DeleteAsync(Guid scheme, CancellationToken ct)
    {
        var (exitCode, _) = await RunAsync($"/delete {scheme}", ct);
        if (exitCode != 0)
            throw new InvalidOperationException($"No se pudo eliminar el plan {scheme} (código {exitCode}).");
    }

    public Task ApplyStaticValuesAsync(Guid scheme, AuraConfig config, CancellationToken ct)
    {
        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.ProcessorMin, 5);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.ProcessorMin, 5);
        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.ProcessorMax, 100);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.ProcessorMax, 100);

        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.EnergyPerformancePreference, 0);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.EnergyPerformancePreference, 70);

        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.PerformanceBoostMode, 2);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.PerformanceBoostMode, 4);

        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.PerformanceBoostPolicy, 60);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.PerformanceBoostPolicy, 40);

        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.CoreParkingMin, 100);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.CoreParkingMin, 50);
        WriteAcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.CoreParkingMax, 100);
        WriteDcValue(scheme, PowerSettingIds.SubProcessor, PowerSettingIds.CoreParkingMax, 100);

        WriteAcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.VideoIdle, 600);
        WriteDcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.VideoIdle, 180);
        WriteAcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.StandbyIdle, 1800);
        WriteDcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.StandbyIdle, 900);

        WriteAcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.HibernateIdle, 0);
        WriteDcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.HibernateIdle,
            config.HibernateInStandby ? (uint)config.HibernateAfter.TotalSeconds : 0);

        WriteAcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.RtcWake, 1);
        WriteDcValue(scheme, PowerSettingIds.SubSleep, PowerSettingIds.RtcWake, 0);

        WriteDcValue(scheme, PowerSettingIds.SubButtons, PowerSettingIds.BatteryLevelLow, 15);
        WriteDcValue(scheme, PowerSettingIds.SubButtons, PowerSettingIds.BatteryActionCritical, 2);

        return Task.CompletedTask;
    }

    public uint ReadAcValue(Guid scheme, Guid subGroup, Guid setting)
    {
        var rc = NativeMethods.PowerReadACValueIndex(IntPtr.Zero, ref scheme, ref subGroup, ref setting, out var value);
        return rc == 0 ? value : uint.MaxValue;
    }

    public uint ReadDcValue(Guid scheme, Guid subGroup, Guid setting)
    {
        var rc = NativeMethods.PowerReadDCValueIndex(IntPtr.Zero, ref scheme, ref subGroup, ref setting, out var value);
        return rc == 0 ? value : uint.MaxValue;
    }

    public bool WriteAcValue(Guid scheme, Guid subGroup, Guid setting, uint value) =>
        NativeMethods.PowerWriteACValueIndex(IntPtr.Zero, ref scheme, ref subGroup, ref setting, value) == 0;

    public bool WriteDcValue(Guid scheme, Guid subGroup, Guid setting, uint value) =>
        NativeMethods.PowerWriteDCValueIndex(IntPtr.Zero, ref scheme, ref subGroup, ref setting, value) == 0;

    private static Guid? ParseFirstGuid(string text)
    {
        var match = Regex.Match(text, "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}");
        return match.Success && Guid.TryParse(match.Value, out var guid) ? guid : null;
    }

    private static async Task<(int ExitCode, string Output)> RunAsync(string arguments, CancellationToken ct)
    {
        var info = new ProcessStartInfo("powercfg.exe", arguments)
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8
        };

        using var process = Process.Start(info)
            ?? throw new InvalidOperationException("No se pudo iniciar powercfg.exe.");

        var output = await process.StandardOutput.ReadToEndAsync(ct);
        var error = await process.StandardError.ReadToEndAsync(ct);
        await process.WaitForExitAsync(ct);

        return (process.ExitCode, output + error);
    }
}