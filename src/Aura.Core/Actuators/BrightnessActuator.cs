using System.Management;
using Aura.Core.Sensors;

namespace Aura.Core.Actuators;

/// <summary>Control de brillo del panel interno vía WMI. No afecta monitores externos.</summary>
public sealed class BrightnessActuator
{
    private readonly BrightnessSensor _sensor = new();

    public int? Read() => _sensor.Read();

    public bool TrySet(int percent)
    {
        var value = Math.Clamp(percent, 0, 100);
        try
        {
            using var searcher = new ManagementObjectSearcher("root/WMI", "SELECT * FROM WmiMonitorBrightnessMethods");
            foreach (ManagementObject instance in searcher.Get())
            {
                using (instance)
                {
                    using var parameters = instance.GetMethodParameters("WmiSetBrightness");
                    parameters["Timeout"] = 1;
                    parameters["Brightness"] = value;
                    instance.InvokeMethod("WmiSetBrightness", parameters, null);
                    return true;
                }
            }
        }
        catch
        {
            // Panel sin control WMI (externo/DisplayLink).
        }

        return false;
    }
}