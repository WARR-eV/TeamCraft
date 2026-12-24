// SPDX-License-Identifier: MPL-2.0
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;
using Forms = System.Windows.Forms;

namespace TeamCraft.InventorAddIn
{
    /// <summary>
    /// The one place where the ribbon meets the actions a desktop app may or
    /// may not have (welcome.capabilities).
    /// </summary>
    internal sealed class RibbonActions
    {
        public const string CheckOutMany = "check_out_many";
        public const string CheckInAllOpen = "check_in_all";
        public const string GetOutdatedOpen = "get_outdated";
        public const string NewItemFromFile = "new_item";

        private readonly CadSession session;

        public RibbonActions(CadSession session) => this.session = session;

        /// <summary>The connected desktop app has this action.</summary>
        public bool Offers(string capability) => session.Offers(capability);

        public bool AnyToCheckOut => session.CanCheckOut.Count > 0;

        /// <summary>An open file is checked out by the user.</summary>
        public bool AnyMine => session.Documents.Any(d => session.ButtonsFor(d.Path).CheckIn);

        public bool AnyOutdated => session.OutdatedCount > 0;

        /// <summary>Lets the user pick the files (none ticked), then asks for them.</summary>
        public void CheckOutSeveral(Forms.IWin32Window owner)
        {
            var picked = PickFilesDialog.Ask(owner, session.CanCheckOut);
            if (picked != null && picked.Count > 0)
            {
                session.CheckOutMany(picked);
            }
        }

        public void CheckInAll() => session.CheckInAll();

        public void GetOutdated() => session.GetOutdated();

        public bool NewItem(string path) => session.NewItem(path);
    }
}
