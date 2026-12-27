// SPDX-License-Identifier: MPL-2.0
namespace TeamCraft.InventorAddIn
{
    /// <summary>A button of the ribbon with its own code: the ribbon only shows it and calls it.</summary>
    internal interface IRibbonFeature
    {
        /// <summary>Stable id, also the end of the command's internal name, e.g. <c>check_assembly</c>.</summary>
        string Id { get; }

        /// <summary>The button's text.</summary>
        string Label { get; }

        /// <summary>What happens, one or two sentences.</summary>
        string Tip { get; }

        /// <summary>Name of the picture in <c>inventor/icons</c>, without the ending.</summary>
        string Icon { get; }

        /// <summary>Why the button is gray now; <c>null</c> when it can be used. Called often: no slow calls into Inventor.</summary>
        string? WhyNot();

        /// <summary>The click, on Inventor's main thread.</summary>
        void Run();
    }
}
