/* SPDX-License-Identifier: MPL-2.0 */
// The 2D preview of drawings (DXF) and board files (Gerber, Excellon): a
// zoomable canvas with a switch per layer and what the server could measure
// (src/drawing.rs). Used by the web pages (files/drawing.html,
// files/board.html) and the desktop app, which passes its own loader to
// TeamCraftDrawing.mount(host, { load, name }). Everything from the file is
// written with text nodes or drawn on the canvas.
(function () {
  "use strict";

  /** Colour −1: the page's text colour. */
  var FOREGROUND = -1;

  /** How opaque the layers of a board are that lie over others. */
  var ALPHA = { "mask-top": 0.45, "mask-bottom": 0.45, "paste-top": 0.6, "paste-bottom": 0.6 };

  function node(tag, className, text) {
    var n = document.createElement(tag);
    if (className) n.className = className;
    if (text !== undefined) n.textContent = text;
    return n;
  }

  function number(value, digits) {
    var text = value.toFixed(digits);
    var locale = window.TeamCraftLocale;
    return locale ? locale.decimal(text) : text;
  }

  function css(color, foreground) {
    if (color === FOREGROUND) return foreground;
    return "#" + ("000000" + color.toString(16)).slice(-6);
  }

  /** The lines of text about a drawing; only what the server is sure of. */
  function summary(d) {
    var lines = [];
    if (d.unit) lines.push("Drawing unit: " + d.unit);
    if (d.size_mm) {
      lines.push("Size: " + number(d.size_mm[0], 2) + " × " + number(d.size_mm[1], 2) + " mm");
    }
    var cut = d.cut;
    if (cut) {
      if (cut.outer_area_mm2 !== null) {
        lines.push("Area inside the outer contour: " + number(cut.outer_area_mm2, 1) + " mm²");
      }
      lines.push("Cut length: " + number(cut.length_mm, 1) + " mm");
      lines.push("Closed contours: " + cut.contours);
    }
    if (d.holes) lines.push("Drilled holes: " + d.holes);
    if (d.slots) lines.push("Slots: " + d.slots);
    if (d.skipped) lines.push("Entities not shown: " + d.skipped);
    return lines;
  }

  /** The box around the lines and text anchors of the visible layers. */
  function visibleBounds(layers) {
    var b = null;
    function grow(x, y) {
      if (!b) b = [x, y, x, y];
      if (x < b[0]) b[0] = x;
      if (y < b[1]) b[1] = y;
      if (x > b[2]) b[2] = x;
      if (y > b[3]) b[3] = y;
    }
    function shape(s) {
      if (s.e) return; // what erases adds nothing
      var r = (s.w || 0) / 2;
      for (var i = 0; i + 1 < s.p.length; i += 2) {
        grow(s.p[i] - r, s.p[i + 1] - r);
        grow(s.p[i] + r, s.p[i + 1] + r);
      }
      (s.g || []).forEach(shape);
    }
    layers.forEach(function (layer) {
      if (!layer.visible) return;
      layer.shapes.forEach(shape);
      layer.texts.forEach(function (t) { grow(t.x, t.y); });
    });
    return b;
  }

  var ALIGN = ["left", "center", "right"];
  var BASELINE = ["alphabetic", "bottom", "middle", "top"];

  function mount(host, options) {
    var disposed = false;
    var data = null;
    var view = null; // { x, y, scale }: the point in the middle, pixels per unit
    var observer = null;
    var drag = null;

    host.textContent = "";
    var info = node("div", "drawing-info");
    var layerList = node("fieldset", "drawing-layers");
    var canvas = node("canvas", "drawing-canvas");
    canvas.tabIndex = 0;
    canvas.setAttribute("aria-label", "2D view of " + (options.name || "the drawing"));
    var status = node("p", "small muted", "Loading the drawing …");
    status.setAttribute("role", "status");
    var reset = node("button", "small", "Fit to view");
    reset.type = "button";
    host.appendChild(info);
    host.appendChild(layerList);
    host.appendChild(canvas);
    host.appendChild(reset);
    host.appendChild(status);
    layerList.hidden = true;

    function fit() {
      var b = data && (visibleBounds(data.layers) || data.bounds);
      if (!b) return;
      var w = canvas.clientWidth || 800;
      var h = canvas.clientHeight || 500;
      var scale = 0.92 * Math.min(w / Math.max(b[2] - b[0], 1e-9), h / Math.max(b[3] - b[1], 1e-9));
      view = { x: (b[0] + b[2]) / 2, y: (b[1] + b[3]) / 2, scale: scale };
      draw();
    }

    function draw() {
      if (disposed || !data || !view) return;
      var ratio = window.devicePixelRatio || 1;
      var w = canvas.clientWidth;
      var h = canvas.clientHeight;
      if (!w || !h) return;
      canvas.width = Math.round(w * ratio);
      canvas.height = Math.round(h * ratio);
      var g = canvas.getContext("2d");
      if (!g) return;
      g.setTransform(ratio, 0, 0, ratio, 0, 0);
      var foreground = window.getComputedStyle(canvas).color;
      function sx(x) { return w / 2 + (x - view.x) * view.scale; }
      function sy(y) { return h / 2 - (y - view.y) * view.scale; }

      /** An empty canvas of the same size, to compose something on its own. */
      function scratch() {
        var c = document.createElement("canvas");
        c.width = canvas.width;
        c.height = canvas.height;
        var cg = c.getContext("2d");
        cg.setTransform(ratio, 0, 0, ratio, 0, 0);
        return cg;
      }

      function compose(target, source, alpha) {
        target.save();
        target.setTransform(1, 0, 0, 1, 0, 0);
        target.globalAlpha = alpha;
        target.globalCompositeOperation = "source-over";
        target.drawImage(source.canvas, 0, 0);
        target.restore();
      }

      // A board can have thousands of pads with cut-outs: they share one
      // canvas, and only the pixels around a pad are cleared and copied.
      var shared = null;
      function composed(on, s, layerColor) {
        var b = visibleBounds([{ visible: true, shapes: s.g, texts: [] }]);
        if (!b) return;
        var x0 = Math.max(0, Math.floor((sx(b[0]) - 2) * ratio));
        var y0 = Math.max(0, Math.floor((sy(b[3]) - 2) * ratio));
        var x1 = Math.min(canvas.width, Math.ceil((sx(b[2]) + 2) * ratio));
        var y1 = Math.min(canvas.height, Math.ceil((sy(b[1]) + 2) * ratio));
        if (x1 <= x0 || y1 <= y0) return;
        if (!shared) shared = scratch();
        var own = shared;
        shared = null; // an object inside this one takes a canvas of its own
        own.save();
        own.setTransform(1, 0, 0, 1, 0, 0);
        own.clearRect(x0, y0, x1 - x0, y1 - y0);
        own.restore();
        s.g.forEach(function (part) { paint(own, part, layerColor); });
        on.save();
        on.setTransform(1, 0, 0, 1, 0, 0);
        on.globalCompositeOperation = s.e ? "destination-out" : "source-over";
        on.drawImage(own.canvas, x0, y0, x1 - x0, y1 - y0, x0, y0, x1 - x0, y1 - y0);
        on.restore();
        shared = own;
      }

      function paint(on, s, layerColor) {
        if (s.g && s.g.length) {
          composed(on, s, layerColor);
          return;
        }
        var color = css(s.c === undefined || s.c === null ? layerColor : s.c, foreground);
        on.globalCompositeOperation = s.e ? "destination-out" : "source-over";
        on.fillStyle = color;
        on.strokeStyle = color;
        var width = (s.w || 0) * view.scale;
        on.lineWidth = Math.max(width, 1);
        on.lineCap = s.w === undefined || s.w === null ? "butt" : "round";
        on.lineJoin = s.w === undefined || s.w === null ? "miter" : "round";
        if (s.p.length === 2) {
          var x = sx(s.p[0]);
          var y = sy(s.p[1]);
          if (width > 3) {
            on.beginPath();
            on.arc(x, y, width / 2, 0, 2 * Math.PI);
            on.fill();
          } else {
            on.fillRect(x - 1.5, y - 1.5, 3, 3);
          }
          return;
        }
        on.beginPath();
        on.moveTo(sx(s.p[0]), sy(s.p[1]));
        for (var i = 2; i + 1 < s.p.length; i += 2) on.lineTo(sx(s.p[i]), sy(s.p[i + 1]));
        if (s.f) on.fill();
        else on.stroke();
      }

      data.layers.forEach(function (layer) {
        if (!layer.visible) return;
        // a layer with areas that erase is composed before it is put on the rest
        var alone = ALPHA[layer.role] !== undefined || layer.shapes.some(function (s) { return s.e; });
        var on = alone ? scratch() : g;
        layer.shapes.forEach(function (s) { paint(on, s, layer.color); });
        if (alone) compose(g, on, ALPHA[layer.role] || 1);
        g.globalCompositeOperation = "source-over";
        layer.texts.forEach(function (t) {
          // the height of a DXF text is that of a capital letter
          var px = t.h * view.scale / 0.72;
          if (px < 3 || px > 4000) return;
          g.save();
          g.translate(sx(t.x), sy(t.y));
          g.rotate(-t.a * Math.PI / 180);
          g.font = px + "px sans-serif";
          g.textAlign = ALIGN[t.ax] || "left";
          g.textBaseline = BASELINE[t.ay] || "alphabetic";
          g.fillStyle = css(t.c === undefined || t.c === null ? layer.color : t.c, foreground);
          g.fillText(t.s, 0, 0);
          g.restore();
        });
      });
    }

    function zoom(factor, px, py) {
      if (!view) return;
      var w = canvas.clientWidth;
      var h = canvas.clientHeight;
      var next = Math.min(Math.max(view.scale * factor, 1e-9), 1e9);
      // the point under the pointer stays where it is
      var dx = px - w / 2;
      var dy = h / 2 - py;
      view.x += dx / view.scale - dx / next;
      view.y += dy / view.scale - dy / next;
      view.scale = next;
      draw();
    }

    function pan(dx, dy) {
      if (!view) return;
      view.x -= dx / view.scale;
      view.y += dy / view.scale;
      draw();
    }

    canvas.addEventListener("pointerdown", function (e) {
      drag = { x: e.clientX, y: e.clientY };
      canvas.setPointerCapture(e.pointerId);
    });
    canvas.addEventListener("pointermove", function (e) {
      if (!drag) return;
      pan(e.clientX - drag.x, e.clientY - drag.y);
      drag = { x: e.clientX, y: e.clientY };
    });
    canvas.addEventListener("pointerup", function () { drag = null; });
    canvas.addEventListener("pointercancel", function () { drag = null; });
    canvas.addEventListener("wheel", function (e) {
      e.preventDefault();
      var box = canvas.getBoundingClientRect();
      zoom(Math.exp(-e.deltaY * 0.0015), e.clientX - box.left, e.clientY - box.top);
    }, { passive: false });
    canvas.addEventListener("dblclick", fit);
    canvas.addEventListener("keydown", function (e) {
      var w = canvas.clientWidth / 2;
      var h = canvas.clientHeight / 2;
      if (e.key === "ArrowLeft") pan(40, 0);
      else if (e.key === "ArrowRight") pan(-40, 0);
      else if (e.key === "ArrowUp") pan(0, 40);
      else if (e.key === "ArrowDown") pan(0, -40);
      else if (e.key === "+" || e.key === "=") zoom(1.25, w, h);
      else if (e.key === "-") zoom(0.8, w, h);
      else if (e.key === "0") fit();
      else return;
      e.preventDefault();
    });
    reset.addEventListener("click", fit);

    function layerSwitch(layer) {
      var label = node("label", "check");
      var box = node("input");
      box.type = "checkbox";
      box.checked = layer.visible;
      box.addEventListener("change", function () {
        layer.visible = box.checked;
        draw();
      });
      var swatch = node("canvas", "drawing-swatch");
      swatch.width = 10;
      swatch.height = 10;
      var g = swatch.getContext("2d");
      label.appendChild(box);
      label.appendChild(swatch);
      label.appendChild(document.createTextNode(layer.name));
      layerList.appendChild(label);
      if (g) {
        g.fillStyle = css(layer.color, window.getComputedStyle(canvas).color);
        g.fillRect(0, 0, 10, 10);
      }
    }

    function show(found) {
      if (disposed) return;
      data = found;
      summary(data).forEach(function (line) { info.appendChild(node("p", "drawing-fact", line)); });
      data.notes.forEach(function (note) { info.appendChild(node("p", "hint", note)); });
      layerList.appendChild(node("legend", "", "Layers"));
      data.layers.forEach(layerSwitch);
      layerList.hidden = false;
      status.textContent = "Drag to pan, wheel to zoom, double-click to fit.";
      fit();
      if (window.ResizeObserver) {
        observer = new window.ResizeObserver(draw);
        observer.observe(canvas);
      }
      canvas.setAttribute("data-ready", "true");
    }

    function fail(error) {
      if (disposed) return;
      status.textContent = String((error && error.message) || error);
      status.className = "flash flash-error";
      canvas.setAttribute("data-ready", "error");
    }

    Promise.resolve().then(options.load).then(show).catch(fail);

    return {
      dispose: function () {
        disposed = true;
        if (observer) observer.disconnect();
      }
    };
  }

  window.TeamCraftDrawing = { mount: mount, summary: summary, visibleBounds: visibleBounds };

  // Web pages: <div id="drawing-view" data-src [data-name]>.
  var host = document.getElementById("drawing-view");
  if (host && host.getAttribute("data-src")) {
    mount(host, {
      name: host.getAttribute("data-name"),
      load: function () {
        return fetch(host.getAttribute("data-src"), { credentials: "same-origin" }).then(function (response) {
          if (response.ok) return response.json();
          return response.json().then(
            function (body) {
              throw new Error((body && body.error && body.error.message) || "The preview could not be loaded.");
            },
            function () { throw new Error("The preview could not be loaded."); }
          );
        });
      }
    });
  }
})();
