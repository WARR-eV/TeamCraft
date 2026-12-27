// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Inv = Inventor;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The buttons of the ribbon group <em>Model</em>, in the order they appear.</summary>
    internal static class RibbonFeatures
    {
        /// <summary>
        /// One line per feature: <c>() =&gt; new XyzFeature(app, session, host)</c>.
        /// A feature that cannot be made is logged and left out; the others stay.
        /// </summary>
        public static IReadOnlyList<IRibbonFeature> All(Inv.Application app, CadSession session, InventorHost host)
        {
            var makers = new Func<IRibbonFeature>[]
            {
                () => new CheckAssemblyFeature(host, session),
                () => new StateColorsFeature(app, session, host),
                () => new PropertyUpdateFeature(host, session),
            };
            var features = new List<IRibbonFeature>();
            foreach (var make in makers)
            {
                WindowsHost.Guard("model feature", () => features.Add(make()));
            }
            return features;
        }
    }
}
