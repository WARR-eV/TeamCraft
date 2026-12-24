// SPDX-License-Identifier: MPL-2.0
using System;

namespace TeamCraft.Cad
{
    /// <summary>
    /// <c>place</c>, beside the session: a transport around the real one that
    /// answers the desktop app's <c>place</c> and tells it which assembly is
    /// being edited (<c>active</c>). Create it, give it to the
    /// <see cref="CadSession"/> as its transport, then <see cref="Attach"/>.
    /// </summary>
    public sealed class PlaceChannel : ICadTransport
    {
        private readonly ICadTransport inner;
        private readonly ICadHost host;
        private readonly IPlaceHost place;
        private CadSession? session;
        private bool placing;
        private bool told;
        private string? last;

        /// <summary>Wraps <paramref name="inner"/>.</summary>
        public PlaceChannel(ICadTransport inner, ICadHost host, IPlaceHost place)
        {
            this.inner = inner;
            this.host = host;
            this.place = place;
        }

        /// <summary>Follows the session: the active document and whether the desktop app can place.</summary>
        public void Attach(CadSession attached)
        {
            session = attached;
            attached.Changed += Tell;
        }

        /// <inheritdoc/>
        public void Open(ICadLink link) => inner.Open(new Tap(this, link));

        /// <inheritdoc/>
        public bool Send(string line) => inner.Send(line);

        /// <inheritdoc/>
        public void Close() => inner.Close();

        /// <inheritdoc/>
        public void BeforeIntent() => inner.BeforeIntent();

        // the desktop app hears of each change once; after a new connection again
        private void Tell()
        {
            if (session == null || !session.Offers("place"))
            {
                told = false;
                return;
            }
            var path = session.Active?.Path;
            var assembly = path != null && path.EndsWith(OpenRules.AssemblyExtension, StringComparison.OrdinalIgnoreCase) ? path : null;
            if (told && assembly == last)
            {
                return;
            }
            told = inner.Send(Protocol.Active(assembly));
            last = assembly;
        }

        private string? Refusal(PlaceRequest request, out string? assembly)
        {
            assembly = place.ActiveAssembly;
            var state = assembly == null ? null : session?.Find(assembly)?.State;
            return PlaceRules.Refusal(request, assembly, state, place.Busy);
        }

        // answers first: loading a large assembly takes longer than the desktop app waits
        private void Take(PlaceRequest request)
        {
            var refusal = placing ? "Another file is still being placed." : Refusal(request, out _);
            if (refusal != null)
            {
                inner.Send(Protocol.PlaceAck(request.Id, false, refusal, 0));
                return;
            }
            placing = true;
            inner.Send(Protocol.PlaceAck(request.Id, true, "", host.MainWindow));
            host.Post(() =>
            {
                try
                {
                    Do(request);
                }
                finally
                {
                    placing = false;
                }
            });
        }

        private void Do(PlaceRequest request)
        {
            var name = CadSession.FileName(request.Path);
            var result = "failed";
            string text;
            // asked again: the user went on working meanwhile
            var refusal = Refusal(request, out var assembly);
            if (refusal != null)
            {
                text = refusal;
            }
            else if (place.Contains(request.Path, assembly!))
            {
                text = PlaceRules.Circle(request.Path, assembly!);
            }
            else
            {
                var into = CadSession.FileName(assembly!);
                switch (place.Insert(request.Path, assembly!))
                {
                    case Inserted.Picking:
                        result = "picking";
                        text = $"Click in Inventor to place {name} into {into}.";
                        break;
                    case Inserted.AtOrigin:
                        result = "placed";
                        text = $"{name} was placed at the origin of {into}.";
                        break;
                    case Inserted.Declined:
                        text = $"{name} was not placed.";
                        break;
                    default:
                        text = $"Inventor could not place {name}.";
                        break;
                }
            }
            inner.Send(Protocol.PlaceDone(request.Id, result, text));
        }

        private sealed class Tap : ICadLink
        {
            private readonly PlaceChannel channel;
            private readonly ICadLink link;

            public Tap(PlaceChannel channel, ICadLink link)
            {
                this.channel = channel;
                this.link = link;
            }

            public void Opened() => link.Opened();

            public void Closed(string? why) => link.Closed(why);

            // on any thread: parsing is free of state, the rest is posted
            public void Received(string line)
            {
                link.Received(line);
                if (Protocol.Parse(line) is PlaceRequest request)
                {
                    channel.host.Post(() => channel.Take(request));
                }
            }
        }
    }
}
