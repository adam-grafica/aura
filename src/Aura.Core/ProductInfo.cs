namespace Aura.Core;

/// <summary>
/// Identidad del producto en un solo sitio: la versión que anuncian la CLI y la cabecera del
/// corpus no puede divergir. El ensamblado no lleva Versión propia, así que se declara aquí.
/// </summary>
public static class ProductInfo
{
    public const string Name = "Aura";
    public const string Version = "0.0.1";
    public const string Description = "agente de fluidez y energía";
}
