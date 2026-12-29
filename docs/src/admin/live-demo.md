# Live demo

A public, read-only TeamCraft that visitors try in seconds: the demo data of
the README screenshots (the openly licensed NIST CAD models, a multi-level
BOM, change orders, a change request, simulations, an as-built unit and a
restricted project group) plus what only the demo shows (mass properties
from a material library, custom attributes, an alternate part, the CAD
archive, a gallery of CATIA V5, Creo, Rhino and SketchUp models and a change
order waiting for the visitor's review), one public account whose password
the login page shows, and a reset to the newest image every night. Why it
works this way: [Research: a hosted live demo](../research/live-demo.md).

**What the server does.** With `TEAMCRAFT_DEMO_USER` (the public account) and
`TEAMCRAFT_DEMO_PASSWORD` (its password, shown on the login page) set:

* the login page names the account and fills in the user name;
* every page shows a *Live demo* banner with a link to the install;
* that account reads everything a CAD editor of its groups may read – pages,
  3D previews, BOMs, search, downloads, the REST API – but every request that
  is not `GET`/`HEAD` is refused with *This is a read-only live demo* (403),
  sign-out excepted. It cannot change its password, create API tokens or watch
  items;
* the desktop app signs in to that account through the browser like
  anywhere else, but under a **random computer name** (`demo-computer-…`):
  visitors share the account, so the real name of their computer is neither
  shown on the confirmation page nor stored in the token name or the audit
  log. The app reads what the browser reads and every change is refused;
  its token disappears with the nightly reset (`demo.sh reset` restores the
  database);
* wrong passwords for that account count per client address only, so nobody
  can lock every visitor out;
* every other account – your administrator – works as usual.

Never set `TEAMCRAFT_DEMO_USER` on a server with real data: it makes an
account public.

## What you need

* A small Linux server with Docker – 2 CPU cores, 4 GB RAM and 20 GB disk
  are plenty; the 3D conversions are the heaviest part.
* A DNS name for it (for example `demo.<your domain>`) and a reverse proxy
  with TLS in front (the steps below use Caddy, which fetches the
  certificate itself). **No own domain, or the server sits behind NAT**
  (no open port 443)? Use [Tailscale Funnel](#3b-alternative-tailscale-funnel)
  instead: it gives the server a public `https://<machine>.<tailnet>.ts.net`
  address with a certificate, without a port forwarding or DNS record.
* `git`, `curl` and `jq` on the server, to load the demo data.

## 1. Install TeamCraft

```sh
curl -fsSL https://raw.githubusercontent.com/WARR-eV/TeamCraft/main/deploy/install.sh | bash
```

When the installer offers to create the first administrator, name it
**`admin`** (the seed script signs in with that name) and store its password
in a root-only file:

```sh
sudo sh -c 'umask 077; cat > /opt/teamcraft/secrets/admin_password'   # type the password, then Ctrl+D
```

The demo should show what `main` can do: set `TEAMCRAFT_VERSION=edge` in
`/opt/teamcraft/.env` (or a release tag, for a quieter demo). Without a
`--version` the installer writes the newest release there, and the demo stays
on that release until you move it
([Upgrades](#upgrades-and-new-demo-data)).

## 2. Configure the demo

Add to `/opt/teamcraft/teamcraft.env`:

```sh
TEAMCRAFT_PUBLIC_URL=https://demo.example.org
TEAMCRAFT_INSTANCE_NAME="TeamCraft live demo"
TEAMCRAFT_DEMO_USER=demo
TEAMCRAFT_DEMO_PASSWORD=try-teamcraft
```

Leave e-mail, Mattermost, webhooks and the assistant unconfigured. Apply it:

```sh
cd /opt/teamcraft && sudo docker compose pull && sudo docker compose up -d
```

## 3. TLS in front

`/etc/caddy/Caddyfile` (see also [Reverse proxy and TLS](docker.md#reverse-proxy-and-tls)):

```text
demo.example.org {
    reverse_proxy 127.0.0.1:8080
}
```

`sudo systemctl reload caddy`, then open `https://demo.example.org/login` –
the page names the demo account.

## 3b. Alternative: Tailscale Funnel

For a server behind NAT or without an own domain – the hosted TeamCraft demo
runs this way. Tailscale Funnel publishes one local port of a machine in your
tailnet on the internet, under the machine's `ts.net` name, with TLS done by
Tailscale; nothing is opened in the router and no Caddy is needed.

1. Install Tailscale on the server and add it to your tailnet
   (`sudo tailscale up`). In the admin console, enable **MagicDNS** and
   **HTTPS certificates**, and allow Funnel for this machine (the
   `funnel` node attribute in the tailnet policy).
2. Publish TeamCraft's local port (the compose file binds it to
   `127.0.0.1:8080`) – `--bg` keeps it after a restart:

   ```sh
   sudo tailscale funnel --bg 8080
   sudo tailscale funnel status      # shows the public https://….ts.net address
   ```

3. Use that address as the public URL in `/opt/teamcraft/teamcraft.env`
   (step 2), then `cd /opt/teamcraft && sudo docker compose up -d`:

   ```sh
   TEAMCRAFT_PUBLIC_URL=https://<machine>.<tailnet>.ts.net
   ```

Then open `https://<machine>.<tailnet>.ts.net/login` – the page names the
demo account. Everywhere below, read that address for
`https://demo.example.org`.

Check once that wrong passwords are counted per visitor: on one device, sign
in as `demo` with a wrong password until the login page answers *too many
attempts*; then sign in as `demo` with the right password from another
network (a phone on mobile data). If that works, each visitor has their own
counter. If it is refused too, the server sees every visitor under one
address (the proxy passes no `X-Forwarded-For`, or it is not in `TEAMCRAFT_TRUSTED_PROXIES`), and anyone typing wrong
passwords for `demo` locks it for everybody for 15 minutes (see
[Sign-in](configuration.md#sign-in)).

Funnel is meant for small traffic (Tailscale limits its bandwidth); for a
demo announced widely, a server with a public address and Caddy (step 3)
holds more.

## 4. Load the demo data

Once, against the still empty server (only `admin` exists):

```sh
git clone --depth 1 https://github.com/WARR-eV/TeamCraft.git ~/teamcraft-src
cd ~/teamcraft-src
sudo BASE_URL=http://127.0.0.1:8080 \
     ADMIN_PASSWORD_FILE=/opt/teamcraft/secrets/admin_password \
     DEMO_PASSWORD=try-teamcraft \
     bash scripts/seed-demo.sh
```

`scripts/seed-demo.sh` uses the seeding of the screenshot script
(`scripts/screenshots.sh`): two editors, the project groups ROVER and LAB,
the NIST files, BOM, change orders, change request, simulations, the NX
model of the enclosure and the as-built unit. Then it adds what only the demo
shows:

* a **material library** with the densities of the ROVER materials, and the
  STEP file as the geometry of the bracket and the clamp – the *Mass
  properties* of the sensor mast come from the 3D files;
* **custom attributes** (surface treatment, general tolerances, protection
  class, operating temperature, supplier part number, RoHS) with values, the
  make/buy/standard class of the bought and standard parts, and SOLIDWORKS as
  the default CAD program of ROVER;
* a second-source nut as an **alternate** of the hex nut, a 3D-printed
  prototype **superseded** by the machined bracket and sent to the **CAD
  archive**, and an open **trash request** for the supplier's copy of the
  bracket;
* the internal group **GALLERY** (numbered `GALLERY-PRT-0001` …) with one
  item per model of CATIA V5, Creo (also one stored in inches), STEP AP242
  with PMI, Rhino and SketchUp – NIST files and the MIT-licensed test models
  of rhino3dm and OpenSKP, each with its licence file;

then it creates the account `demo` (a CAD editor of ROVER, not a member of
the restricted group LAB, so the demo also shows what stays hidden) with
`DEMO_PASSWORD`, which must be the value of `TEAMCRAFT_DEMO_PASSWORD`, and a
change order that waits for its review: every visitor finds it on the
dashboard, in the worklist and under the bell, and the review form answers
that the demo is read-only. Last, it converts every 3D preview and thumbnail
once (`WARM_PREVIEWS=0` skips that), so the first visitors do not wait. It
takes several minutes.

## 5. Snapshot and nightly reset

```sh
sudo mkdir -p /opt/teamcraft/demo
sudo cp ~/teamcraft-src/deploy/demo/demo.sh /opt/teamcraft/demo/
sudo bash /opt/teamcraft/demo/demo.sh snapshot
sudo bash /opt/teamcraft/demo/demo.sh reset      # try it once by hand
```

`snapshot` dumps the database through the database container (the TeamCraft
image has no PostgreSQL tools) to `/opt/teamcraft/demo/demo-db.dump`;
`reset` stops TeamCraft, empties the schema, restores the snapshot and starts
TeamCraft again – it also starts it again when the restore fails. `update`
first pulls the newest image of `TEAMCRAFT_VERSION` (with `edge`: the newest
`main`), then resets; TeamCraft starts with that image and applies its newer
migrations to the restored snapshot. No Docker volume is deleted, and the
vault stays (the demo account cannot write to it; the cached previews stay
warm). Every night at 03:15, in `/etc/cron.d/teamcraft-demo`:

```text
15 3 * * * root bash /opt/teamcraft/demo/demo.sh update >>/var/log/teamcraft-demo.log 2>&1
```

With `reset` instead of `update` the demo keeps its image until you pull one
yourself.

## 6. Check before you announce it

* `https://demo.example.org/login` names `demo` and its password; signing in
  works.
* The dashboard, *Vault*, an item page, the BOM of the sensor mast assembly,
  the 3D view of the mounting bracket and of the NX enclosure, a change
  order, the simulation results and the as-built unit open.
* The *Mass properties* of the sensor mast show a mass, centre of gravity
  and inertia; the mounting bracket lists its surface treatment and
  tolerances among its attributes.
* The group *CAD format gallery* lists its models with pictures, and the
  CATIA V5, Creo, Rhino and SketchUp models open in 3D.
* *Archive* lists the 3D-printed prototype; the supplier's copy of the
  bracket shows the open trash request.
* The dashboard of `demo` shows the hex nut change order waiting for its
  review.
* *Edit* on a revision, *Check out*, *Approve* in that review and *Account →
  API tokens* answer *This is a read-only live demo*.
* The restricted test rig shows *Restricted item* in its BOM.
* The next morning `/var/log/teamcraft-demo.log` ends with *reset done*.

## 7. Link it

Add the address to the top of `README.md` (the *Live demo* badge in the
badge row, and the *Try the live demo* line with the sign-in under the
dashboard screenshot) and to the table of
`docs/src/index.md`; move the entry in `docs/OPEN_WORK.md` to done. The
hosted TeamCraft demo is linked this way:
<https://teamcraft-demo.tailc7ef5b.ts.net> (account `demo`, password
`try-teamcraft`).

## Upgrades and new demo data

* **A new image of the same tag** (`edge`, `latest`): the nightly `update`
  pulls it (step 5) – nothing else to do. By hand:
  `sudo bash /opt/teamcraft/demo/demo.sh update`.
* **A new release, when the demo runs a release** (`TEAMCRAFT_VERSION=0.4.0`
  in `/opt/teamcraft/.env`): `update` only pulls that version again, so the
  demo stays on it. Move it with the installer of a checkout of the new
  release's tag, then reseed – the snapshot of the old release lacks what the
  new one shows:

  ```sh
  git clone --depth 1 --branch v0.4.0 https://github.com/WARR-eV/TeamCraft.git ~/teamcraft-src
  bash ~/teamcraft-src/deploy/install.sh --version 0.4.0 --no-admin --yes
  sudo cp ~/teamcraft-src/deploy/demo/demo.sh /opt/teamcraft/demo/
  sudo bash /opt/teamcraft/demo/demo.sh reseed ~/teamcraft-src
  ```

  (With an older checkout in `~/teamcraft-src`, move it aside first.) Run
  from a checkout, the installer takes that checkout's compose file, writes
  the version into `.env`, keeps `teamcraft.env`, the secrets, the published
  port and the trusted proxies, pulls the image and restarts. The server
  migrates the old demo data first; `reseed` then replaces it.
* **A demo set up before 0.3.2** has a `demo.sh` that knows only `snapshot`
  and `reset`, and its cron line runs `reset`, which never pulls an image –
  such a demo still runs the image of the day it was set up, also with
  `edge`. Move it as for a new release above; the copy of `demo.sh` brings
  `update` and `reseed`, then switch the cron line to `update` (step 5). Its
  `.env` may lack `TEAMCRAFT_TRUSTED_PROXIES` (written by the installer since
  0.2.12); the installer adds it – the Docker networks, for a port published
  on `127.0.0.1`. Without it the server would see every visitor under the
  address of the Docker network, and wrong passwords for the demo account
  would lock it for everybody.
* **New demo data** (the seeding changed, or the demo no longer shows what
  TeamCraft can do): update the checkout and the copy of `demo.sh`, then
  reseed:

  ```sh
  git -C ~/teamcraft-src pull
  sudo cp ~/teamcraft-src/deploy/demo/demo.sh /opt/teamcraft/demo/
  sudo bash /opt/teamcraft/demo/demo.sh reseed ~/teamcraft-src
  ```

  `reseed` pulls the newest image, empties the database, starts TeamCraft,
  creates `admin` again with the password of
  `/opt/teamcraft/secrets/admin_password` (unless
  `TEAMCRAFT_BOOTSTRAP_ADMIN_*` created it already), runs
  `scripts/seed-demo.sh` of the checkout with the `TEAMCRAFT_DEMO_PASSWORD`
  of `teamcraft.env` and takes a new snapshot – the nightly reset goes back to
  that one from then on. The checkout must fit the image: `main` for `edge`,
  the release's tag for a release (with the `--depth 1` clone of step 4:
  `git fetch --depth 1 origin tag v0.4.0`, then `git checkout v0.4.0`). If the
  seeding stops with an error, the snapshot stays the old one: `demo.sh reset`
  (or the next night) brings the previous demo back. The vault keeps the files
  of the previous seeding; they are content-addressed, so the same files are
  stored once.
