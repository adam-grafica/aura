using System.Diagnostics;
using Aura.Core.Sensors;

namespace Aura.Core.Tests;

public sealed class ThermalProbe
{
    [Fact]
    public async Task ThrottleSensor_ReturnsASampleInThisMachine()
    {
        var sensor = new ThrottleSensor();
        var watch = Stopwatch.StartNew();

        sensor.RefreshIfStale();
        for (var i = 0; i < 60 && sensor.Current is null; i++) await Task.Delay(1000);

        Assert.True(
            sensor.Current is not null,
            $"sin muestra tras {watch.Elapsed.TotalSeconds:0} s");

        Console.WriteLine($"PRIMERA MUESTRA: {sensor.Current} en {watch.Elapsed.TotalSeconds:0.0} s");

        // Una segunda llamada no debe bloquear: la anterior sigue siendo valida.
        var again = Stopwatch.StartNew();
        sensor.RefreshIfStale();
        var value = sensor.Current;
        again.Stop();

        Console.WriteLine($"SEGUNDA LECTURA: {value} en {again.Elapsed.TotalMilliseconds:0} ms");
        Assert.True(again.ElapsedMilliseconds < 50);
    }
}