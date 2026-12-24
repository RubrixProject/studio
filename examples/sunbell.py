"""Build Sunbell Quay through the public CLI and MCP tools. Only writes to a new project."""
from pathlib import Path
import argparse
import json
import math
import random
import shutil
import struct
import subprocess
import zlib


def sources(folder):
    """Write original source assets, never cooked data or editor files."""
    folder.mkdir()
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    # Coral and cream woven awning stripes, with a tiny border at both hems.
    cloth = bytearray()
    for y in range(64):
        cloth.append(0)
        for x in range(64):
            col = (246, 85, 49) if (x // 8) % 2 == 0 else (255, 235, 179)
            if y in (4, 5, 58, 59):
                col = (19, 76, 94)
            cloth.extend(col)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0))
    (folder / "cloth.png").write_bytes(png + chunk(b"IDAT", zlib.compress(cloth)) + chunk(b"IEND", b""))

    # Two-sided, faceted painted sails. Each colour has its own glTF material.
    def mesh(file, groups):
        data = bytearray()
        accessors, views, primitives, paints = [], [], [], []
        for i, (colour, vertices) in enumerate(groups):
            offset = len(data)
            for x, y, z in vertices:
                data.extend(struct.pack("<fff", -x, y, -z))
            views.append(dict(buffer=0, byteOffset=offset, byteLength=len(data) - offset))
            accessors.append(dict(bufferView=i, componentType=5126, count=len(vertices), type="VEC3"))
            paints.append(dict(doubleSided=True, pbrMetallicRoughness=dict(baseColorFactor=[*colour, 1], metallicFactor=0)))
            primitives.append(dict(attributes=dict(POSITION=i), material=i))
        buf = dict(byteLength=len(data))
        doc = dict(asset=dict(version="2.0"), buffers=[buf], bufferViews=views, accessors=accessors,
                   materials=paints, meshes=[dict(primitives=primitives)], nodes=[dict(mesh=0)], scenes=[dict(nodes=[0])], scene=0)
        if file.endswith("gltf"):
            buf["uri"] = "pennant.bin"
            (folder / buf["uri"]).write_bytes(data)
            (folder / file).write_text(json.dumps(doc, indent=2), encoding="utf-8")
        else:
            text = json.dumps(doc).encode()
            text += b" " * (-len(text) % 4)
            (folder / file).write_bytes(struct.pack("<4sIIII", b"glTF", 2, 28 + len(text) + len(data), len(text), 0x4e4f534a)
                                         + text + struct.pack("<II", len(data), 0x004e4942) + data)
    mesh("pennant.gltf", [((1, 0.62, 0.04), [(-0.4, 0, 0), (0.4, 0, 0), (0, -0.84, 0.13)])])
    mesh("sails.glb", [
        ((1, 0.94, 0.69), [(0.08, 3.9, 0), (1.7, 0.38, 0), (0.6, 0.52, 0.25),
                            (0.08, 3.9, 0), (0.6, 0.52, 0.25), (0.08, 0.6, 0)]),
        ((0.95, 0.12, 0.04), [(-0.08, 3.24, 0), (-0.08, 0.62, 0), (-1.38, 0.82, 0)]),
    ])


def town():
    rng = random.Random(910)
    edits, ids = [], {}
    serial = 0

    def add(op, name, **fields):
        nonlocal serial
        serial += 1
        key = str(serial)
        edits.append(dict(op=op, name=name, id=key, **fields))
        ids[name] = key
        return key

    scene = add("scene", "Sunbell Quay")
    sails = add("import", "Mainsail and jib", source="assets/sails.glb")
    flag = add("import", "Swallowtail", source="assets/pennant.gltf")
    cloth = add("import", "Signal cloth", source="assets/cloth.png")
    fabric = add("material", "Awning stripes", paint=dict(texture=cloth, roughness=0.92))
    lantern = add("material", "Lantern glass", paint=dict(colour="#ffae37", glow=[3.5, 1.24, 0.27]))
    brass = add("material", "Brushed brass", paint=dict(colour="#ffc157", roughness=0.32, metal=0.56))
    sea = add("material", "Lagoon", paint=dict(colour="#098ba3", roughness=0.43))
    blue, dark, wood, honey, cream, red = "#166481", "#17364b", "#905137", "#da8549", "#ffedc7", "#e34831"
    space = scene

    def obj(name, p=(0, 0, 0), size=(1, 1, 1), colour=None, shape="block", rot=(0, 0, 0),
            parent=None, solid=False, material=None, mesh=None, lamp=None, camera=None, prefab=None):
        parts = {}
        if colour or material or mesh:
            parts["visual"] = dict(shape=shape, colour=colour or "#ffffff", material=material, mesh=mesh)
        if solid:
            parts["body"] = dict(shape=shape, friction=0.72)
        if lamp:
            parts["lamp"] = dict(light=lamp, reach=6)
        if camera:
            parts["camera"] = dict(target=camera[0], fov=camera[1])
        return add("create", name, scene=space, parent=parent, parts=parts, prefab=prefab,
                   transform=dict(position=p, scale=size, rotation=rot))

    def inst(template, name, p, yaw=0, size=1, parent=None):
        return add("instantiate", name, scene=scene, prefab=template, parent=parent,
                   transform=dict(position=p, scale=[size] * 3, rotation=[0, yaw, 0]))

    def cyl(name, at, diameter, height, colour, **kw):
        return obj(name, at, (diameter, height, diameter), colour, "cylinder", **kw)

    def ring(parent, name, radius, height, count, size, colour, **kw):
        for i in range(count):
            angle = i * 360 / count
            a = math.radians(angle)
            obj(name, (radius * math.sin(a), height, radius * math.cos(a)), size,
                colour, rot=(0, angle, 0), parent=parent, **kw)

    # Reusable templates are ordinary editable object trees.
    pine = space = add("prefab", "Sea pine")
    cyl("Trunk", (0, 0.85, 0), 0.29, 1.7, wood, solid=True)
    for i, green in enumerate(["#0c6261", "#12816b", "#28a16d"]):
        obj("Needles", (0, 1.75 + i * 0.77, 0), (2.05 - i * 0.42, 2.12, 2.05 - i * 0.42), green, "cone")
    beacon = space = add("prefab", "Brass wayfinder")
    cyl("Foot", (0, 0.11, 0), 0.54, 0.22, dark, solid=True)
    cyl("Spar", (0, 1.15, 0), 0.16, 2.24, blue, solid=True)
    cyl("Gold rim", (0, 2.16, 0), 0.52, 0.12, None, material=brass)
    obj("Glow", (0, 2.5, 0), (0.39, 0.58, 0.39), material=lantern, lamp=[1.8, 0.76, 0.19])
    obj("Flared cap", (0, 2.95, 0), (0.84, 0.44, 0.84), blue, "cone")
    for x in [-0.2, 0.2]:
        obj("Frame", (x, 2.5, 0.18), (0.04, 0.63, 0.05), dark)
    boat = space = add("prefab", "Sailing dinghy")
    obj("Hull", (0, 0.14, 0), (3.9, 0.52, 1.45), dark, "ball")
    obj("Gunwale", (0, 0.29, 0), (3.96, 0.22, 1.51), honey, "ball")
    cyl("Mast", (0, 2.23, 0), 0.085, 4.12, wood)
    obj("Canvas", mesh=sails)
    obj("Streamer", (0.35, 4.08, 0), (0.78, 0.23, 0.07), red)
    cottage = space = add("prefab", "Pilot house")
    wall = obj("Limewashed walls", (0, 1.46, 0), (4.4, 2.92, 3.6), cream, solid=True)
    for side in (-1, 1):
        obj("Pitched roof", (side * 1.16, 3.5, 0), (4.16, 1.37, 2.34), red, "wedge", (0, side * 90, 0))
        obj("Eave", (side * 2.31, 2.83, 0), (0.16, 0.22, 4.2), wood)
        for z in (-0.86, 0.86):
            obj("Side shutter", (side * 2.22, 1.62, z), (0.1, 1.08, 0.74), blue)
        x = side * 1.38
        obj("Window", (x, 1.61, 1.83), (0.93, 1.14, 0.1), dark)
        obj("Window light", (x, 1.62, 1.89), (0.76, 0.91, 0.05), "#ffba5e")
        for size in [(0.075, 1.10, 0.07), (0.86, 0.065, 0.07)]:
            obj("Mullion", (x, 1.61, 1.93), size, cream)
    obj("Door", (0, 1.04, 1.85), (1.15, 2.08, 0.13), blue)
    obj("Door knob", (0.38, 1.02, 1.96), (0.13, 0.13, 0.095), material=brass)
    obj("Chimney", (-1.15, 3.89, -0.6), (0.52, 1.5, 0.53), cream)
    obj("Chimney pot", (-1.15, 4.61, -0.6), (0.69, 0.24, 0.71), wood)
    obj("Market shade", (0, 2.44, 2.28), (3.7, 0.13, 1.15), material=fabric, rot=(13, 0, 0))
    space = scene
    cam = obj("Harbour view", (18, 16, 36), camera=((0, 3.65, 0.5), 43))
    walk = obj("Arrival", (-3.6, 5.6, 20.7), camera=((0, 4.6, -4), 54))
    obj("Bell gallery", (-13.6, 9.2, 4.3), camera=((0, 7.5, -6.5), 51))
    edits.append(dict(op="spawn", scene=scene, position=[0, 0.08, 15.6]))
    edits.append(dict(op="environment", scene=scene, values=dict(
        direction=[-0.44, 0.78, 0.6], sun=[0.94, 0.91, 0.8], zenith=[0.065, 0.3, 0.58],
        horizon=[0.55, 0.79, 0.88], fog=0.00155)))
    water = obj("Lagoon and reefs")
    obj("Sea", (0, -1.02, 0), (2300, 1, 2300), material=sea, shape="plane", parent=water)
    for i in range(540):
        x, z = rng.uniform(-60, 60), rng.uniform(-55, 45)
        obj("Sun glint", (x, -1.007 + i % 4 * 0.002, z), (rng.uniform(0.35, 2.8), 0.012, rng.uniform(0.05, 0.21)),
            rng.choice(["#65d3ce", "#c5f6df", "#138fa7", "#18bbc0"]), parent=water)
    reef = random.Random(64)
    for i in range(44):
        angle = rng.uniform(0, math.tau)
        distance = rng.uniform(41, 96)
        x, z = distance * math.sin(angle), distance * math.cos(angle)
        d = rng.uniform(5, 18)
        if z > 16 and x > -3:
            continue
        r = obj("Outcrop", (x, -1, z), parent=water)
        cyl("Sea stack", (0, 0, 0), d, d * 0.43, "#57727c", parent=r)
        cyl("Grass cap", (0, d * 0.21, 0), d * 1.02, 0.55, "#90bf54", parent=r)
        for j in range(12):
            a = math.tau*j/12
            sx, sz = 0.46*d*math.cos(a), 0.46*d*math.sin(a)
            scale, high = reef.uniform(0.17,0.36)*d, reef.uniform(0.35, 0.79)*d
            obj("Cliff", (sx, 0, sz), (scale,high,scale), reef.choice(["#35465b","#506672","#748080"]),
                rot=(0,j*30,0), parent=r)
            if j%3:
                obj("Moss", (sx,high*0.5,sz), (scale*1.04,0.42,scale*1.04),
                    "#88af44", rot=(0,j*30,0), parent=r)
        for dx in [-0.18, 0.09, 0.21]:
            inst(pine, "Horizon pine", (dx * d, d * 0.22, dx * 7), size=rng.uniform(0.9, 1.65), parent=r)
    # Faint silhouettes across the strait.
    for i in range(42):
        x, z = reef.uniform(-400,170), reef.uniform(-370,-230)
        width = reef.uniform(50,150)
        obj("Far peak",(x,2,z),(width,reef.uniform(32,74),width),"#548398","cone",parent=water)
    for i in range(16):
        x,y,z = reef.uniform(-210,90),reef.uniform(26,45),reef.uniform(-240,-135)
        for offset in (-7,0,6):
            obj("Cloud",(x+offset,y+reef.uniform(-1,1),z),(reef.uniform(15,26),reef.uniform(4,9),9),"#fff5dd","ball",parent=water)
    island = obj("Bell island")
    cyl("Basalt shelf", (0, -1.34, -4), 24, 2.3, "#615e67", parent=island, solid=True)
    cyl("Sandstone rim", (0, -0.45, -4), 23.8, 0.66, "#dcac74", parent=island, solid=True)
    cyl("Grass terrace", (0, -0.15, -4), 23.6, 0.34, "#8ebe54", parent=island, solid=True)
    for i in range(44):
        a = i * math.tau / 44
        x, z = 11.6 * math.sin(a), -4 + 11.6 * math.cos(a)
        if abs(x) < 3.5 and z > 3:
            continue
        obj("Shore stone", (x, -0.63, z), (rng.uniform(1, 2.4), rng.uniform(0.8, 1.9), rng.uniform(1.3, 2.6)),
            rng.choice(["#746d73", "#998883", "#475568"]), rot=(8, i * 8, 6), parent=island)
    for i in range(23):
        a = 0.94 + i * 0.2
        x, z = 10.1 * math.sin(a), -4 + 10.1 * math.cos(a)
        inst(pine, "Windbreak", (x, 0, z), size=rng.uniform(0.68, 1.47), parent=island)
    for i in range(95):
        x, z = rng.uniform(-10, 10), rng.uniform(-12, 6)
        if abs(x) < 2.9 or x*x+(z+4)**2 > 113:
            continue
        obj("Salt bush", (x, 0.22, z), (0.78, 0.68, 0.7), rng.choice(["#65a545", "#427c49", "#c0cf49"]), "ball", parent=island)
        for n in range(3):
            obj("Flower", (x + (n-1)*0.18, 0.51 + n%2*0.07, z + rng.uniform(-0.12, 0.12)), (0.145, 0.15, 0.14),
                rng.choice(["#ffe37a", "#ff7959", "#ffefd4"]), parent=island)
    for i, (x,z,angle) in enumerate([(-6, 1, 27), (6.6,-0.4,-31), (-6,-6.8,44), (6.2,-7,-45)]):
        house = inst(cottage, "Pilot house " + str(i+1), (x, 0.04, z), angle, parent=island)
        if i:
            edits.append(dict(op="override",id=house,child=wall,values=dict(visual=dict(colour=["", "#ffd16c", "#64d2c2", "#fc9672"][i]))))
    # Tower with stacked bands, a lantern gallery and a weather vane.
    tower = obj("Sunbell lighthouse", (0, 0, -6.55), parent=island)
    for i,(diameter, y, height, colour) in enumerate([
        (6.65,0.27,0.54,"#a37859"),(6.26,0.63,0.26,cream),(5.15,1.9,2.4,blue),
        (5.27,3.07,0.18,dark),(4.83,4.14,2.05,cream),(4.56,6.05,1.86,red),
        (4.25,7.87,1.83,cream),(4.02,9.49,1.45,red),(4.28,10.22,0.22,wood),
        (5.06,10.44,0.3,dark),(5.39,10.62,0.14,"#ffc45c"),(3.3,10.99,0.66,blue)]):
        cyl("Tower band", (0,y,0),diameter,height,colour,parent=tower,solid=i<5)
    ring(tower,"Window",2.4,4.24,8,(0.53,1.06,0.16),blue)
    ring(tower,"Porthole",2.11,7.85,8,(0.56,0.67,0.16),dark)
    ring(tower,"Gallery baluster",2.55,11.06,22,(0.084,0.88,0.084),dark)
    ring(tower,"Handrail",2.55,11.49,22,(0.78,0.1,0.1),wood)
    ring(tower,"Lantern framing",1.56,12.25,10,(0.17,2.3,0.17),dark)
    cyl("Beacon lens",(0,12.24,0),2.88,2.12,None,parent=tower,material=lantern)
    cyl("Cupola",(0,13.43,0),4.15,0.21,blue,parent=tower)
    obj("Vermilion roof",(0,14.5,0),(4.33,2.09,4.33),red,"cone",parent=tower)
    cyl("Weather vane",(0,15.78,0),0.11,1.92,None,parent=tower,material=brass)
    obj("Wind flag",(0.9,16.3,0),(1.83,0.7,0.1),"#ffac29",parent=tower)
    for index in range(3):
        obj("Doorstep",(0,0.1+index*0.2,3.8-index*0.32),(2.1,0.22,0.39),cream,parent=tower,solid=True)
    obj("Threshold",(0,1.68,2.5),(1.42,2.3,0.27),wood,parent=tower)
    obj("Arch",(0,2.77,2.5),(1.52,1.38,0.32),wood,"ball",parent=tower)
    obj("Bell plaque",(0,2.5,2.69),(0.52,0.5,0.066),material=brass,parent=tower)
    # A gallery clock and two gold hands, visible from the jetty.
    cyl("Clock bezel",(0,6.1,2.32),1.5,0.18,None,material=brass,parent=tower,rot=(90,0,0))
    cyl("Clock face",(0,6.1,2.43),1.26,0.075,cream,parent=tower,rot=(90,0,0))
    obj("Minute hand",(0.14,6.28,2.48),(0.06,0.51,0.05),dark,rot=(0,0,-38),parent=tower)
    obj("Hour hand",(-0.15,6.17,2.49),(0.092,0.41,0.052),dark,rot=(0,0,65),parent=tower)
    for i in range(12):
        a = i*math.tau/12
        obj("Clock tick",(0.54*math.sin(a),6.1+0.54*math.cos(a),2.484),(0.033,0.11,0.027),
            dark,rot=(0,0,-30*i),parent=tower)
    dock = obj("Arrival pier")
    for i in range(27):
        z = 5.42 + i*0.5
        obj("Cedar plank", (0,0.02,z), (5.2,0.19,0.486), rng.choice(["#be784b","#d9955d","#e5a464","#cb8356"]), parent=dock)
    obj("Pier collider", (0,-0.104,11.9), (5.18,0.43,13.5),parent=dock,solid=True)
    for side in [-1,1]:
        for i in range(6):
            z = 5.6 + i*2.52
            cyl("Pier post",(side*2.43,-0.35,z),0.36,2.26,wood,parent=dock,solid=True)
            cyl("Post cap",(side*2.43,0.79,z),0.43,0.18,cream,parent=dock)
        for z in [-2.7,1.8,5.2]:
            inst(beacon,"Path lantern",(side*2.14,0.08,z),parent=island)
    for i in range(14):
        obj("Promenade",(0,0.04,5-i*0.68),(3.8,0.08,0.64),rng.choice(["#f1cb92","#ffe0af","#ebc793"]),parent=island)
    for x,z,yaw,scale in [(-6,10,26,1.16),(6,12,-23,1.27),(-14,4,-42,1.35),(16,1,39,1.42),(19,-14,-50,0.91),(-15,14,34,1.0)]:
        inst(boat,"Regatta",(x,-0.86,z),yaw,scale,parent=water)
    # Small cresting waves catch the sky around the shoreline.
    for i in range(80):
        a = reef.uniform(0,math.tau)
        r = reef.uniform(12.9,15.2)
        obj("Whitecap",(r*math.sin(a),-0.98,-4+r*math.cos(a)),(reef.uniform(0.33,1.58),0.035,0.12),
            reef.choice(["#56c7c1","#b8f5df","#e8fff7"]),rot=(0,math.degrees(a),0),parent=water)
    edits.append(dict(op="property",id=tower,key="arrival",value=dict(link=dock)))
    first=edits
    edits=[]
    # One reversible addition on the busiest route.
    for side in [-1,1]:
        for i in range(5):
            obj("Brass rail",(side*2.43,0.71,6.86+i*2.52),(0.12,0.125,2.57),None,material=brass,parent=dock,solid=True)
        for z in [8.12,15.68]:
            inst(beacon,"Dock lantern",(side*2.43,0.79,z),size=0.87,parent=dock)
        obj("Festival upright",(side*2.34,2.74,5.6),(0.23,4.56,0.25),blue,parent=dock,solid=True)
    obj("Festival lintel",(0,5.09,5.6),(5.71,0.23,0.28),red,parent=dock,solid=True)
    ribbon=add("material","Lagoon silk",paint=dict(colour="#00bbbb"))
    ivory=add("material","Ivory silk",paint=dict(colour=cream))
    for k in range(7):
        obj("Golden pennant",((k-3)*0.69,5.0,5.61),(0.75,0.75,0.75),mesh=flag,material=[ribbon,None,ivory][k%3],parent=dock)
    edits.append(dict(op="environment",scene=scene,values=dict(direction=[0.72,0.85,0.5],sun=[1.28,0.94,0.64],
                      zenith=[0.045,0.235,0.53],horizon=[0.55,0.73,0.91],ground=[0.11,0.12,0.13],exposure=1.0,fog=0.00128)))
    return scene,cam,walk,first,edits


def make(kit, root):
    root.mkdir(parents=True, exist_ok=False)
    sources(root / "assets")
    scene, cam, walk, first, change = town()

    def cli(*args):
        p = subprocess.run([kit, "--json", root, *args], capture_output=True, timeout=100)
        if p.returncode:
            raise RuntimeError((p.stdout or p.stderr).decode(errors="replace")[:600])
        return json.loads(p.stdout)

    cli("init", "Sunbell Quay")
    server = subprocess.Popen([kit, root, "mcp", "--allow", "edit,import,render,run,loopback"],
                              stdout=subprocess.PIPE, stdin=subprocess.PIPE)
    counter = 0

    def send(method, params, notification=False):
        nonlocal counter
        counter += 1
        msg = dict(jsonrpc="2.0", method=method, params=params)
        if not notification:
            msg["id"] = counter
        server.stdin.write(json.dumps(msg, separators=(",", ":")).encode()+b"\n")
        server.stdin.flush()
        if notification:
            return
        response = json.loads(server.stdout.readline())
        if response.get("id") != counter or "error" in response:
            raise RuntimeError(str(response)[:500])
        return response["result"]

    def run(**request):
        result = send("tools/call", dict(name="run", arguments=dict(request=request)))
        info = result["structuredContent"]
        if result.get("isError"):
            raise RuntimeError(info)
        if request.get("op") in ("render", "screenshot"):
            assert any(c["type"] == "image" for c in result["content"])
        return info

    evidence = root / "views"
    evidence.mkdir()

    def picture(name, **options):
        info = run(scene=scene, size=[1280,720], **options)
        shutil.copyfile(root / info["file"], evidence / (name+".png"))
        return info

    try:
        send("initialize", dict(protocolVersion="2025-06-18", capabilities={}, clientInfo=dict(name="Quay", version="1")))
        send("notifications/initialized", {}, True)
        assert len(send("tools/list", {})["tools"]) == 3
        run(version=0, label="Raise the island, houses and sailing fleet", edits=first)
        before = (root / "project.json").read_bytes()
        original = cli("build", scene)
        overview = picture("before", op="render", camera=cam)
        batch = dict(version=0, label="Light the festival route and guard the pier", edits=change)
        preview = run(**batch, preview=True)
        assert before == (root / "project.json").read_bytes()
        applied = run(**batch, expected=preview["revision"])
        diff = run(op="changes", limit=50)
        assert preview["changed"] == applied["changed"] == diff["changed"]
        (evidence / "change.json").write_text(json.dumps(diff, indent=2)+"\n", encoding="utf-8")
        final = (root / "project.json").read_bytes()
        after = picture("harbour", op="render", camera=cam)
        assert after["hash"] != overview["hash"]
        run(op="undo")
        assert before == (root / "project.json").read_bytes()
        assert original["hash"] == cli("build", scene)["hash"]
        assert picture("restored", op="render", camera=cam)["hash"] == overview["hash"]
        run(op="redo")
        assert final == (root / "project.json").read_bytes()
        arrival = picture("arrival", op="render", camera=walk)
        motion = [dict(tick=1, buttons=2, axes=[0, 1, 0, -0.15]),
                  dict(tick=42, buttons=3, axes=[0, 1, 0, -0.15]),
                  dict(tick=46, buttons=2, axes=[0, 1, 0, -0.15])]
        avatar = picture("player", op="screenshot", ticks=60, inputs=motion)
        sim = run(op="simulate", scene=scene, ticks=180, inputs=motion)
        multi = run(op="multiplayer", scene=scene, players=4, ticks=240, lag=100, jitter=20, loss=2)
        report = dict(scene=scene, camera=cam, arrival_camera=walk, records=cli("summary")["records"],
                      changed=diff["changed"], undo_exact=True, redo_exact=True, restored_pixels=True,
                      build=after["build"], render=after["timings"], simulation=sim, multiplayer=multi,
                      hashes=[i["hash"] for i in [overview,after,arrival,avatar]])
        (evidence / "report.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
        print(json.dumps({k:report[k] for k in ("records","changed","camera","arrival_camera","build")}))
    finally:
        server.stdin.close()
        server.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("project", type=Path)
    options = parser.parse_args()
    make(options.kit.resolve(), options.project.resolve())
