using System.Xml.Linq;
using Aura.Core.Setup;

namespace Aura.Core.Tests;

public class ScheduledTaskTests
{
    [Fact]
    public void BuildEnsureXml_HasIntervalQuietCommandAndSingleInstance()
    {
        var xml = ScheduledTask.BuildEnsureXml(@"C:\Program Files\Aura\Aura.exe", intervalMinutes: 10);

        Assert.Contains("PT10M", xml);
        Assert.Contains(">ensure<", xml);
        Assert.Contains(@"\Aura Ensure", xml);
        Assert.Contains("IgnoreNew", xml);
        Assert.Contains("HighestAvailable", xml);
        Assert.Contains(@"C:\Program Files\Aura\Aura.exe", xml);
        XDocument.Parse(xml);   // el XML debe ser válido
    }

    [Fact]
    public void BuildEnsureXml_ClampsInterval()
    {
        var xml = ScheduledTask.BuildEnsureXml(@"C:\Aura\Aura.exe", intervalMinutes: 0);
        Assert.Contains("PT1M", xml);
    }
}
