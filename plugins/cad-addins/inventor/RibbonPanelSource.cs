// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Linq;
using TeamCraft.Cad;
using TeamCraft.Cad.Windows;

namespace TeamCraft.InventorAddIn
{
    /// <summary>The session as the panel sees it (<see cref="IPanelSource"/>).</summary>
    internal sealed class RibbonPanelSource : IPanelSource, IDisposable
    {
        private readonly CadSession session;

        public RibbonPanelSource(CadSession session)
        {
            this.session = session;
            session.Changed += Forward;
        }

        public event Action? Changed;

        public PanelModel Snapshot() => new PanelModel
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
            Documents = session.Documents
                .Select(d => PanelDoc.From(d.Path, d.State, session.ButtonsFor(d.Path), d.Changed, d.NotSaved, d.OldInCad))
                .ToList(),
            CanNewItem = session.Offers(RibbonActions.NewItemFromFile),
            CanCheckInAll = session.Offers(RibbonActions.CheckInAllOpen)
                && session.Documents.Any(d => session.ButtonsFor(d.Path).CheckIn),
            CheckOutPaths = session.Offers(RibbonActions.CheckOutMany) ? session.CanCheckOut : Array.Empty<string>(),
            OutdatedCount = session.Offers(RibbonActions.GetOutdatedOpen) ? session.OutdatedCount : 0,
        };

        public void Run(PanelCommand command, IReadOnlyList<string> paths)
        {
            var path = paths.Count > 0 ? paths[0] : null;
            switch (command)
            {
                case PanelCommand.StartDesktop:
                    session.StartDesktop();
                    break;
                case PanelCommand.CheckOut when path != null:
                    session.CheckOut(path);
                    break;
                case PanelCommand.CheckIn when path != null:
                    session.CheckIn(path);
                    break;
                case PanelCommand.GetLatest when path != null:
                    session.GetLatest(path);
                    break;
                case PanelCommand.Show when path != null:
                    session.Show(path);
                    break;
                case PanelCommand.NewItem when path != null:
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
            }
        }

        public void Dispose() => session.Changed -= Forward;

        private void Forward() => Changed?.Invoke();
    }
}
