namespace Aura.Core.Sensors;

/// <summary>
/// Decodifica el bitfield de <c>\Thermal Zone Information(*)\Throttle Reasons</c>.
///
/// Los bits están documentados por Microsoft en la clase ACPI de la zona térmica. Un valor 0
/// significa que el procesador no está limitando ahora mismo: es una respuesta, no una ausencia.
/// </summary>
public static class ThrottleReasons
{
    public const uint Thermal = 0x01;
    public const uint PowerLimit = 0x02;
    public const uint CurrentLimit = 0x04;
    public const uint Prochot = 0x08;

    /// <summary>Texto legible. Sin motivos devuelve "ninguno" para distinguirlo de "sin muestra".</summary>
    public static string Describe(uint reasons)
    {
        if (reasons == 0) return "ninguno";

        var parts = new List<string>(4);
        if ((reasons & Thermal) != 0) parts.Add("térmico");
        if ((reasons & PowerLimit) != 0) parts.Add("límite de potencia");
        if ((reasons & CurrentLimit) != 0) parts.Add("límite de corriente");
        if ((reasons & Prochot) != 0) parts.Add("PROCHOT");

        var unknown = reasons & ~(Thermal | PowerLimit | CurrentLimit | Prochot);
        if (unknown != 0) parts.Add($"otros (0x{unknown:X})");

        return string.Join(", ", parts);
    }

    /// <summary>Solo los motivos que degradan de verdad: térmico y PROCHOT.</summary>
    public static bool IsThermal(uint reasons) => (reasons & (Thermal | Prochot)) != 0;
}