// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;

namespace TeamCraft.Cad.Windows
{
    public sealed partial class StatusPanel
    {
        /// <summary>A panel for <paramref name="session"/>; create it on the user-interface thread.</summary>
        public StatusPanel(CadSession session)
            : this(new PanelSessionSource(session))
        {
        }
    }

    /// <summary>The panel's model from a <see cref="CadSession"/>.</summary>
    public sealed class PanelSessionSource : IPanelSource
    {
        private readonly CadSession session;

        /// <summary>A source for <paramref name="session"/>.</summary>
        public PanelSessionSource(CadSession session) => this.session = session;

        /// <inheritdoc/>
        public event Action? Changed
        {
            add => session.Changed += value;
            remove => session.Changed -= value;
        }

        /// <inheritdoc/>
        public PanelModel Snapshot()
        {
            var docs = session.Documents
                .Select(d => PanelDoc.From(d.Path, d.State, session.ButtonsFor(d.Path), d.Changed, d.NotSaved, d.OldInCad))
                .ToList();
            return new PanelModel
            {
                Link = session.Link switch
                {
                    LinkState.Connected when !session.SignedIn => PanelLink.NotSignedIn,
                    LinkState.Connected when !session.ServerReachable => PanelLink.ServerUnreachable,
                    LinkState.Connected => PanelLink.Connected,
                    LinkState.Connecting => PanelLink.Connecting,
                    LinkState.Refused => PanelLink.Refused,
                    _ => PanelLink.NotRunning,
                },
                User = session.User,
                LinkText = session.LinkText,
                CanStart = session.CanStartDesktop,
                Notice = session.Notice,
                ActivePath = session.Active?.Path,
                Within = session.Within,
                Documents = docs,
                CanNewItem = session.Offers("new_item"),
                CanCheckInAll = session.Offers("check_in_all"),
                CanCheckOutMany = session.Offers("check_out_many"),
                OutdatedCount = session.Offers("get_outdated") ? session.OutdatedCount : 0,
                ReloadCount = session.OldInCad.Count,
            };
        }

        /// <inheritdoc/>
        public void Run(PanelCommand command, IReadOnlyList<string> paths)
        {
            var path = paths.Count > 0 ? paths[0] : "";
            switch (command)
            {
                case PanelCommand.StartDesktop:
                    session.StartDesktop();
                    break;
                case PanelCommand.CheckOut:
                    session.CheckOut(path);
                    break;
                case PanelCommand.CheckIn:
                    session.CheckIn(path);
                    break;
                case PanelCommand.GetLatest:
                    session.GetLatest(path);
                    break;
                case PanelCommand.Show:
                    session.Show(path);
                    break;
                case PanelCommand.NewItem:
                    session.NewItem(path);
                    break;
                case PanelCommand.CheckOutMany:
                    session.CheckOutMany(paths);
                    break;
                case PanelCommand.CheckInAll:
                    session.CheckInAll();
                    break;
                case PanelCommand.GetOutdated:
                    session.GetOutdated();
                    break;
                case PanelCommand.Reload:
                    session.Reload();
                    break;
            }
        }
    }
}
