using System.Management;

namespace Aura.Core.Sensors;

public sealed class BrightnessSensor
{
    public int? Read()
    {
        try
        {
            using var searcher = new ManagementObjectSearcher("root/WMI", "SELECT CurrentBrightness FROM WmiMonitorBrightness");
            foreach (ManagementObject item in searcher.Get())
            {
                using (item)
                {
                    var raw = item["CurrentBrightness"];
                    if (raw is null) continue;
                    return Convert.ToInt32(raw);
                }
            }
        }
        catch
        {
            // Panel externo, DisplayLink o WMI no disponible.
        }

        return null;
    }
}