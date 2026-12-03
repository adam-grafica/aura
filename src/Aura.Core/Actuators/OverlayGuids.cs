namespace Aura.Core.Actuators;

public static class OverlayGuids
{
    public static readonly Guid Balanced = Guid.Empty;
    public static readonly Guid Performance = Guid.Parse("ded574b5-45a0-4f42-8737-46345c09c238");
    public static readonly Guid Eco = Guid.Parse("961cc777-2547-4f9d-8174-7d86181b8a7a");

    public static Guid For(PowerProfile profile) => profile switch
    {
        PowerProfile.Performance => Performance,
        PowerProfile.Balanced => Balanced,
        _ => Eco
    };

    public static PowerProfile? From(Guid guid)
    {
        if (guid == Performance) return PowerProfile.Performance;
        if (guid == Eco) return PowerProfile.Eco;
        if (guid == Balanced) return PowerProfile.Balanced;
        return null;
    }
}