namespace Aura.Core.Power;

public static class PowerSettingIds
{
    public static readonly Guid BalancedScheme = Guid.Parse("381b4222-f694-41f0-9685-ff5bb260df2e");

    public static readonly Guid SubProcessor = Guid.Parse("54533251-82be-4824-96c1-47b60b740d00");
    public static readonly Guid SubSleep = Guid.Parse("238c9fa8-0aad-41ed-83f4-97be242c8f20");
    public static readonly Guid SubButtons = Guid.Parse("4f971e89-eebd-4455-a8de-9e59040e7347");
    public static readonly Guid SubVideo = Guid.Parse("7516b95f-f776-4464-8c53-06167f40cc99");

    public static readonly Guid ProcessorMin = Guid.Parse("893dee8e-2bef-41e0-89c6-b55d0929964c");
    public static readonly Guid ProcessorMax = Guid.Parse("bc5038f7-23e0-4960-96da-33abaf5935ec");
    public static readonly Guid EnergyPerformancePreference = Guid.Parse("36687f9e-e3a5-4dbf-b1dc-15eb381c6863");
    public static readonly Guid PerformanceBoostMode = Guid.Parse("be337238-0d82-4146-a960-4f3749d470c7");
    public static readonly Guid PerformanceBoostPolicy = Guid.Parse("45bcc044-d885-43e2-8605-ee0ec6e96b59");
    public static readonly Guid CoreParkingMin = Guid.Parse("0cc5b647-c1df-4637-891a-dec35c318583");
    public static readonly Guid CoreParkingMax = Guid.Parse("ea062031-0e34-4ff1-9b6d-eb1059334028");

    public static readonly Guid HibernateIdle = Guid.Parse("9d7815a6-7ee4-497e-8888-515a05f02364");
    public static readonly Guid StandbyIdle = Guid.Parse("29f6c1db-86da-48c5-9fdb-f2b67b1f44da");
    public static readonly Guid VideoIdle = Guid.Parse("3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e");
    public static readonly Guid RtcWake = Guid.Parse("bd3b718a-0680-4d9d-8ab2-e1d2b4ac806d");
    public static readonly Guid AdaptiveBrightness = Guid.Parse("fbd9aa66-9553-4097-ba44-ed6e9d65eab8");

    public static readonly Guid BatteryLevelLow = Guid.Parse("8183ba9a-e910-48da-8769-14ae6dc1170a");
    public static readonly Guid BatteryActionCritical = Guid.Parse("637ea02f-bbcb-4015-8e2c-a1c7b9c0b546");
}