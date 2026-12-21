#!/usr/bin/env bash
# Loads the demo data of the README screenshots into a fresh TeamCraft and
# adds the public, read-only account of a hosted live demo
# (docs/src/admin/live-demo.md): two editors, the project group ROVER with the
# NIST CAD models, a multi-level BOM, a released and a pending change order, a
# change request, two simulations with results, the NX model of the
# enclosure, an as-built unit and the restricted group LAB. On top of that,
# data only the demo shows: a material library and the mass properties of the
# sensor mast, custom attributes and make/buy/standard classes, an alternate
# part, a superseded prototype in the CAD archive, an open trash request, the
# group GALLERY with CATIA V5, Creo, STEP AP242, Rhino and SketchUp models, and
# a change order waiting for the demo account's review. Builds nothing.
#
#   BASE_URL=http://127.0.0.1:8080 ADMIN_PASSWORD_FILE=/opt/teamcraft/secrets/admin_password \
#     DEMO_PASSWORD=try-teamcraft scripts/seed-demo.sh
#
# Environment:
#   BASE_URL             TeamCraft address                    (http://127.0.0.1:8080)
#   ADMIN_PASSWORD_FILE  password of the existing administrator "admin"
#                        (TEAMCRAFT_BOOTSTRAP_ADMIN_*); unset: the first-start
#                        page creates it, which only a server on localhost offers,
#                        with the one-time code of its setup link in SETUP_CODE
#   DEMO_USER            the public account               (demo; = TEAMCRAFT_DEMO_USER)
#   DEMO_PASSWORD        its password, at least 10 characters (= TEAMCRAFT_DEMO_PASSWORD)
#   FIXTURES             NIST CAD files                       (tests/fixtures/cad/nist)
#   CAD_FIXTURES         the other CAD sample files (rhino3dm/, openskp/)
#                                                             (the folder above FIXTURES)
#   WARM_PREVIEWS        0: do not convert the 3D previews ahead (1)
#
# Run it once against an EMPTY database, from the repository root (curl and
# jq needed), then take the snapshot the nightly reset goes back to
# (deploy/demo/demo.sh snapshot) – `deploy/demo/demo.sh reseed` does all of
# that in one step. The other passwords and tokens are generated per run and
# never printed.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
DEMO_USER=${DEMO_USER:-demo}
DEMO_PASSWORD=${DEMO_PASSWORD:?set DEMO_PASSWORD to the value of TEAMCRAFT_DEMO_PASSWORD}
WARM_PREVIEWS=${WARM_PREVIEWS:-1}
if [[ ${#DEMO_PASSWORD} -lt 10 ]]; then
    echo "DEMO_PASSWORD must have at least 10 characters" >&2
    exit 2
fi

# The seeding of the screenshot script; sourced, it captures nothing.
# shellcheck source=scripts/screenshots.sh
source "$here/screenshots.sh"

CAD_FIXTURES=${CAD_FIXTURES:-$(dirname "$FIXTURES")}
for dir in "$CAD_FIXTURES/rhino3dm" "$CAD_FIXTURES/openskp"; do
    [[ -d $dir ]] || die "fixture folder '$dir' not found (set CAD_FIXTURES)"
done

# ---------------------------------------------------------------------------
# Data only the live demo shows. The screenshot run (scripts/screenshots.sh)
# leaves it out: its desktop clicks rely on the rows of the data above.
# ---------------------------------------------------------------------------

# file_id KEY FILENAME [WHO] – the id of a file in the item's latest revision.
file_id() {
    local key=$1 filename=$2 who=${3:-admin} id
    id=$(api "$who" GET "/items/${NUM[$key]}/revisions/latest/files" |
        jq -r --arg f "$filename" '[.[] | select(.filename == $f)][0].id // empty')
    [[ -n $id ]] || die "${NUM[$key]} has no file $filename"
    printf '%s' "$id"
}

# web_form WHO PATH WHAT CURL-ARGS… – a form post of the web UI; it answers
# with a redirect, also when it shows an error as a flash message.
web_form() {
    local who=$1 path=$2 what=$3 code
    shift 3
    code=$(web "$who" "$path" "$@")
    [[ $code == 303 || $code == 302 ]] || die "$what failed (HTTP $code)"
}

# demo_mass – the material library (the densities of the materials the ROVER
# parts name) and the geometry file of the two parts that hold several CAD
# programs' files of their model, so the mass properties of the sensor mast
# come from the 3D files instead of "geometry ambiguous".
demo_mass() {
    log "filling the material library"
    local m
    for m in "Aluminium 6061-T6:2700" "Aluminium 7075-T6:2810" "Aluminium 5083:2660" \
        "Polycarbonate, UV stabilised:1200" "Alloy steel, black oxide:7850" \
        "Alloy steel, blue coated:7850" "Zinc-plated steel:7850" "Stainless steel 1.4301:7900" \
        "PLA, 3D printed:1240"; do
        web_form admin /materials "adding the material ${m%:*}" \
            --data-urlencode "name=${m%:*}" --data-urlencode "density=${m##*:}" \
            --data-urlencode "notes=Typical density (demo data)"
    done
    log "  $(api admin GET /materials | jq 'if type == "array" then length else (.materials | length) end') materials"

    log "choosing the geometry file of the bracket and the clamp (STEP)"
    local clamp_step
    clamp_step=$(file_id clamp cable_clamp.stp jlopez)
    # checked out by admin and jlopez at the end of seed()
    web_form admin "/revisions/${REV[bracket]}/mass/geometry" "the geometry of ${NUM[bracket]}" \
        --data-urlencode "geometry_file=$STEP_FILE"
    web_form jlopez "/revisions/${REV[clamp]}/mass/geometry" "the geometry of ${NUM[clamp]}" \
        --data-urlencode "geometry_file=$clamp_step"
}

# demo_attributes – custom attributes with values, make/buy/standard classes
# and the default CAD program of ROVER.
demo_attributes() {
    log "custom attributes and classification"
    local def key
    for def in \
        '{"key":"surface_treatment","label":"Surface treatment","data_type":"choice","item_types":["part"],
          "choices":["None","Anodised type II","Anodised type III, black","Passivated","Black oxide","Zinc plated"]}' \
        '{"key":"tolerance_class","label":"General tolerances","data_type":"choice","item_types":["part"],
          "choices":["ISO 2768-f","ISO 2768-m","ISO 2768-c"]}' \
        '{"key":"ip_rating","label":"Protection class","data_type":"choice","item_types":["assembly"],
          "choices":["IP54","IP65","IP67"]}' \
        '{"key":"max_temp_c","label":"Max. operating temperature","data_type":"number","unit":"°C"}' \
        '{"key":"supplier_part_number","label":"Supplier part number","data_type":"text"}' \
        '{"key":"rohs","label":"RoHS compliant","data_type":"boolean"}'; do
        japi admin POST /attributes "$def" >/dev/null
    done
    # the revisions checked out at the end of seed(): the bracket by admin, the clamp by jlopez
    japi admin PATCH "/items/${NUM[bracket]}/revisions/latest" \
        '{"attributes":{"surface_treatment":"Anodised type III, black","tolerance_class":"ISO 2768-f","max_temp_c":85,"rohs":true}}' >/dev/null
    japi jlopez PATCH "/items/${NUM[clamp]}/revisions/latest" \
        '{"attributes":{"surface_treatment":"Passivated","supplier_part_number":"CC-16-A2","rohs":true}}' >/dev/null
    checkout mast mchen
    japi mchen PATCH "/items/${NUM[mast]}/revisions/latest" \
        '{"attributes":{"ip_rating":"IP65","max_temp_c":60}}' >/dev/null
    checkin mast mchen
    # make/buy/standard is master data of the item: also for released items
    for key in shcs_s shcs_l fhcs nut; do
        japi mchen PATCH "/items/${NUM[$key]}" '{"classification":"standard"}' >/dev/null
    done
    for key in window clamp; do
        japi mchen PATCH "/items/${NUM[$key]}" '{"classification":"purchased"}' >/dev/null
    done
    japi admin PUT /projects/ROVER/default-cad '{"program":"solidworks","version":"2018"}' >/dev/null
}

# demo_interchange – an alternate of the hex nut (the second-source nut of
# the as-built deviation), a 3D-printed prototype superseded by the machined
# bracket and sent to the CAD archive, and an open trash request for the
# supplier's copy of the bracket.
demo_interchange() {
    log "alternate part, superseded prototype in the archive, trash request"
    SEED_AS=mchen
    item din_nut part "Hex nut DIN 934, A2 stainless (second source)" \
        '{"material":"Stainless steel 1.4301","mass_kg":0.002,"unit_cost":0.04,"classification":"standard",
          "description":"Second-source nut, built into sensor mast unit RVR-0007 (as-built deviation)."}'
    checkin din_nut
    japi mchen POST "/items/${NUM[nut]}/alternates" "$(jq -nc --arg i "${NUM[din_nut]}" \
        '{item: $i, note: "Second source, same thread; accepted on unit RVR-0007.", two_way: true}')" >/dev/null

    item proto part "Mounting bracket, 3D-printed prototype" \
        '{"material":"PLA, 3D printed","description":"First prototype of the mounting bracket, printed for the fit check."}'
    attach proto "$FIXTURES/ctc-01/step/nist_ctc_01_asme1_rd.stp" bracket_prototype.stp >/dev/null
    checkin proto
    japi mchen PUT "/items/${NUM[proto]}/supersession" "$(jq -nc --arg i "${NUM[bracket]}" \
        '{item: $i, note: "Replaced by the machined 7075 bracket."}')" >/dev/null
    # mchen manages ROVER: the item goes to the archive at once
    japi mchen POST "/items/${NUM[proto]}/trash" \
        '{"reason":"Prototype only, replaced by the machined bracket. Kept for the fit-check report."}' >/dev/null
    # jlopez is a CAD editor of ROVER: a request a manager decides
    japi jlopez POST "/items/${NUM[bracket_copy]}/trash" \
        '{"reason":"Duplicate of the mounting bracket: the similar part search finds the same geometry."}' >/dev/null
    SEED_AS=admin
}

# demo_gallery – the internal group GALLERY: one item per model of the other
# CAD programs whose 3D preview TeamCraft reads, numbered by its own scheme.
# The Rhino and SketchUp models are MIT licensed; their licence goes with them.
demo_gallery() {
    log "adding the project group GALLERY (CATIA V5, Creo, STEP AP242, Rhino, SketchUp)"
    local nist=$FIXTURES rhino=$CAD_FIXTURES/rhino3dm skp=$CAD_FIXTURES/openskp key
    japi admin POST /projects '{"code":"GALLERY","name":"CAD format gallery","description":"Openly licensed sample files of more CAD programs, one model per item, to try the 3D preview: CATIA V5, Creo, STEP AP242 with PMI, Rhino and SketchUp."}' >/dev/null
    japi admin POST /projects/GALLERY/members '{"username":"mchen","manager":true}' >/dev/null
    japi admin PUT /projects/GALLERY/numbering '{"scheme":"{PROJECT}-{TYPE}-{SEQ:4}"}' >/dev/null

    SEED_AS=mchen
    local nist_note="NIST MBE PMI test model (no restrictions on use)."
    item g_catia part "CTC-01 test part, CATIA V5" "$(jq -nc --arg n "$nist_note" \
        '{project: "GALLERY", description: ("The mounting bracket of ROVER as saved by CATIA V5-6R2019. " + $n)}')"
    attach g_catia "$nist/ctc-01/catia-v5/nist_ctc_01_asme1_rd_ct5290_ra.CATPart" >/dev/null
    item g_creo part "CTC-01 test part, Creo 10" "$(jq -nc --arg n "$nist_note" \
        '{project: "GALLERY", description: ("The same part from Creo 10, tessellated from its exact B-rep. " + $n)}')"
    attach g_creo "$nist/ctc-01/creo-10/nist_ctc_01_asme1_rd_cr10030.prt.5" >/dev/null
    item g_creo_inch part "FTC-09 test part, Creo 10 in inches" "$(jq -nc --arg n "$nist_note" \
        '{project: "GALLERY", description: ("A Creo part stored in inches; the preview shows it in millimetres. " + $n)}')"
    attach g_creo_inch "$nist/ftc-09/creo-10/nist_ftc_09_asme1_rd_cr10030.prt.8" >/dev/null
    item g_ap242 part "CTC-01 test part, STEP AP242 with PMI" "$(jq -nc --arg n "$nist_note" \
        '{project: "GALLERY", description: ("STEP AP242 with product and manufacturing information; the PMI is not drawn as geometry. " + $n)}')"
    attach g_ap242 "$nist/ctc-01/step/nist_ctc_01_asme1_ap242-e1.stp" >/dev/null

    local rhino_note="Test model of the rhino3dm library (MIT licence, see the attached licence file)."
    item g_rhino_subd part "Rhino SubD with creases" "$(jq -nc --arg n "$rhino_note" \
        '{project: "GALLERY", description: ("A SubD object without a stored mesh, subdivided for the preview. " + $n)}')"
    attach g_rhino_subd "$rhino/subd_creases.3dm" >/dev/null
    item g_rhino_brep part "Rhino polysurface" "$(jq -nc --arg n "$rhino_note" \
        '{project: "GALLERY", description: ("A polysurface with its stored render mesh. " + $n)}')"
    attach g_rhino_brep "$rhino/sphereDecals.3dm" >/dev/null
    item g_rhino_mesh part "Rhino mesh" "$(jq -nc --arg n "$rhino_note" \
        '{project: "GALLERY", description: ("A mesh object saved by Rhino 8. " + $n)}')"
    attach g_rhino_mesh "$rhino/mesh.3dm" >/dev/null
    for key in g_rhino_subd g_rhino_brep g_rhino_mesh; do
        attach "$key" "$rhino/LICENSE" rhino3dm-LICENSE.txt "Licence of the model (MIT)" >/dev/null
    done

    local skp_note="Test model of the OpenSKP project (MIT licence, see the attached licence file)."
    item g_skp_furniture assembly "SketchUp: chair and table" "$(jq -nc --arg n "$skp_note" \
        '{project: "GALLERY", description: ("Components placed in a SketchUp model. " + $n)}')"
    attach g_skp_furniture "$skp/chair_and_table.skp" >/dev/null
    item g_skp_gondola assembly "SketchUp 2020: gondola" "$(jq -nc --arg n "$skp_note" \
        '{project: "GALLERY", description: ("A larger model saved by SketchUp 2020. " + $n)}')"
    attach g_skp_gondola "$skp/gondola_v20.skp" >/dev/null
    item g_skp_chapel part "SketchUp 2017: chapel" "$(jq -nc --arg n "$skp_note" \
        '{project: "GALLERY", description: ("A building saved by SketchUp 2017. " + $n)}')"
    attach g_skp_chapel "$skp/capilla_quiroz_v17.skp" >/dev/null
    for key in g_skp_furniture g_skp_gondola g_skp_chapel; do
        attach "$key" "$skp/LICENSE" openskp-LICENSE.txt "Licence of the model (MIT)" >/dev/null
    done

    for key in g_catia g_creo g_creo_inch g_ap242 g_rhino_subd g_rhino_brep g_rhino_mesh \
        g_skp_furniture g_skp_gondola g_skp_chapel; do
        checkin "$key"
    done
    SEED_AS=admin
}

# demo_account – the public account: a CAD editor of ROVER (so the pages show
# what an editor sees; the server refuses its changes), not a member of LAB
# (so the demo shows how a restricted group stays hidden). GALLERY is an
# internal group: every signed-in user reads it.
demo_account() {
    local code
    log "creating the public demo account $DEMO_USER"
    printf '%s' "$DEMO_PASSWORD" >"$WORK/pw-$DEMO_USER"
    code=$(web admin /admin/users --data-urlencode "username=$DEMO_USER" \
        --data-urlencode "display_name=Demo visitor" \
        --data-urlencode role=editor \
        --data-urlencode "password@$WORK/pw-$DEMO_USER")
    [[ $code == 303 || $code == 302 ]] || die "creating $DEMO_USER failed (HTTP $code)"
    japi admin POST /projects/ROVER/members "$(jq -nc --arg u "$DEMO_USER" '{username: $u}')" >/dev/null
    # the account signs in with the password the login page shows
    login_web "$DEMO_USER"
}

# demo_review – a change order waiting for the demo account's review: the
# dashboard, the worklist and the bell of every visitor show it, and the
# review form answers that the demo is read-only.
demo_review() {
    log "a change order waiting for the review of $DEMO_USER"
    local eco
    eco=$(japi mchen POST /changes \
        '{"title":"Release of the second-source hex nut","description":"DIN 934 A2 nut as an alternate of 90591A141, built into unit RVR-0007. Same thread, stainless instead of zinc plated.","priority":"normal"}' |
        jq -r '.number')
    japi mchen POST "/changes/$eco/items" "$(jq -nc --arg i "${NUM[din_nut]}" '{item: $i}')" >/dev/null
    japi mchen POST "/changes/$eco/reviewers" "$(jq -nc --arg u "$DEMO_USER" '{username: $u}')" >/dev/null
    japi mchen POST "/changes/$eco/reviewers" '{"username":"admin"}' >/dev/null
    api mchen POST "/changes/$eco/submit" >/dev/null
    log "  $eco waits for $DEMO_USER"
}

# quiet_get PATH – a GET of the REST API as admin; prints the body, or
# nothing for an error (a file without a preview answers 4xx).
quiet_get() {
    curl -sS --max-time 600 -H "@$WORK/auth-admin" "$BASE_URL/api/v1$1" 2>/dev/null || true
}

# warm_previews – converts every 3D preview and thumbnail once, so the
# first visitors do not wait for the conversions. The previews are cached in
# the vault by content hash, which the nightly reset keeps.
warm_previews() {
    log "converting the 3D previews and thumbnails ahead (a few minutes)"
    local number file code converted=0 failed=0
    for number in $(quiet_get '/items?limit=200&archived=include' | jq -r '.items[]?.number' 2>/dev/null); do
        for file in $(quiet_get "/items/$number/revisions/latest/files" |
            jq -r 'if type == "array" then .[].id else empty end' 2>/dev/null); do
            code=$(curl -sS --max-time 600 -H "@$WORK/auth-admin" -o /dev/null -w '%{http_code}' \
                "$BASE_URL/api/v1/files/$file/mesh" 2>/dev/null || true)
            case $code in
            200) converted=$((converted + 1)) ;;
            4??) ;; # no 3D preview for this format
            *)
                failed=$((failed + 1))
                log "  WARNING: the 3D preview of a file of $number answered '$code'"
                ;;
            esac
            curl -sS --max-time 300 -H "@$WORK/auth-admin" -o /dev/null \
                "$BASE_URL/api/v1/files/$file/thumbnail" 2>/dev/null || true
        done
    done
    log "  $converted 3D previews ready, $failed failed"
}

wait_for_server
seed
seed_change_request
seed_simulation
seed_nx
seed_as_built
seed_restricted
demo_mass
demo_attributes
demo_interchange
demo_gallery
demo_account
demo_review
if [[ $WARM_PREVIEWS != 0 ]]; then
    warm_previews
fi
log "demo data ready at $BASE_URL – sign in as $DEMO_USER; next: deploy/demo/demo.sh snapshot"
