# SPDX-License-Identifier: MPL-2.0
"""Writes src/fields_*.inc: the members of every structure of the physics, as the debugger lists them.

Only needed when the C++ sources change. Usage, from any folder which is not in the repository:
    g++ <the includes of the Makefile> -std=c++20 -gdwarf-4 -femit-class-debug-always -O0 -w -c probe.cpp -o probe.o
    python generate.py probe.o <folder src>
"""
import re
import subprocess
import sys

ROOTS = """physics::Vehicle TCoupling neighbour_data track_end_contact physics::cooling_fan
TWest TESt3AL2 TESt4R TEStED TEStEP1 TEStEP2 TLSt TCV1 TCV1L_TR TKE TNESt3 TESt3 TESt TBrake
TDriverHandle TFV4a TFV4aM TMHZ_EN57 TMHZ_K5P TMHZ_6P TM394 TH14K1 TSt113 KnorrD2 Ttest TFD1 TH1405 TFVel6 TFVE408
TPrzeciwposlizg TRapid TPrzekCiagly TPrzek_PZZ TPrzekZalamany TPrzekED TBrakeCyl
physics::st43::DieselElectricCircuit physics::st44::MainCircuit physics::sp32::DieselElectricCircuit
physics::sm41::DieselElectricCircuit physics::SeriesMotorGroups physics::ConsistBrakeBlending
THeater TGrateType TBoilerType TPowerCable TCurrentCollector TAccumulator engine_generator TTransducer
steam::detailed::locomotive steam::detailed::locomotive_output""".split()
# written by hand in reflect.h: containers, unions, sets
BY_HAND = {'TPowerParameters', 'glm::vec3', 'glm::dvec3', 'TTransducer'}
SKIP = {'std', 'const', 'int', 'double', 'float', 'bool', 'char', 'unsigned', 'long', 'short', 'struct', 'class', 'enum',
        'union', 'signed', 'static', 'public', 'private', 'protected'}
IDENT = re.compile(r'[A-Za-z_][\w:]*')
HEAD = re.compile(r'type = (struct|class) ([^{]*)\{')


def ptype(names, probe):
    out = ''
    for k in range(0, len(names), 60):
        args = ['gdb', '-batch', '-ex', 'set print type methods off', '-ex', 'set print type typedefs off']
        for n in names[k:k + 60]:
            args += ['-ex', f'echo @@{n}\\n', '-ex', f'ptype {n}']
        out += subprocess.run(args + [probe], capture_output=True, text=True).stdout
    parts = re.split(r'^@@(.*)$', out, flags=re.M)
    return {parts[i]: parts[i + 1].strip('\n') for i in range(1, len(parts), 2)}


def walk(probe):
    done, order, queue = {}, [], list(ROOTS)
    while True:
        names = [n for n in dict.fromkeys(queue) if n not in done]
        queue = []
        if not names:
            return done, order
        found = ptype(names, probe)
        for n in names:
            done[n] = found.get(n, '')
            m = HEAD.match(done[n])
            if not m:
                continue
            order.append(n)
            text = m.group(2) + '\n' + '\n'.join(
                l for l in done[n][m.end():].split('\n') if l.strip().endswith(';') and not l.strip().startswith('static'))
            for i in IDENT.findall(m.group(2).split(' : ')[0]) + IDENT.findall(text):
                i = i.strip(':')
                if i not in SKIP and not i.startswith('std::'):
                    queue.append(i)


def fields(text):
    """the names of the members, and the pointers left out"""
    names, pointers, depth = [], [], 0
    for line in text.split('\n'):
        l = line.strip()
        if l.endswith('{'):
            depth += 1
        elif l.startswith('}'):
            depth -= 1
            if depth == 0 and l.strip('} ;'):
                names.append(l.strip('} ;'))  # a member of an unnamed structure
        elif depth == 0 and l.endswith(';') and not l.startswith('static'):
            m = re.search(r'([A-Za-z_]\w*)(\[[^\]]*\])*( : \d+)?;$', l)
            if not m:
                continue
            (pointers if re.search(r'\*\s*' + m.group(1), l) else names).append(m.group(1))
    return names, pointers


def main():
    probe, folder = sys.argv[1], sys.argv[2]
    types, order = walk(probe)
    files = {'brakes': [], 'etcs': [], 'vehicle': [], 'components': [], 'steam': []}
    known = set(order)
    for n in order:
        m = HEAD.match(types[n])
        if n in BY_HAND or 'std::array' in m.group(2) or types[n].endswith(']'):  # and the names of arrays
            continue
        if m.group(2).split(' : ')[0].strip() != n:  # another name of a structure
            continue
        bases = [b for b in re.findall(r'(?:public|private|protected) ([\w:]+)', m.group(2)) if b in known]
        names, pointers = fields(types[n][m.end():])
        if names == ['bits'] or names in (['_M_elems'], ['_M_t']):
            continue
        out = [f'BEGIN({n})'] + [f'BASE({b})' for b in bases] + [f'F({f})' for f in names]
        lines, line = [], ''
        for word in out + ['END']:
            if len(line) + len(word) > 128:
                lines.append(line)
                line = '   '
            line += (' ' if line else '') + word
        lines.append(line)
        if pointers:
            lines.append('// left out, pointers: ' + ', '.join(pointers))
        base = n.split('::')
        where = ('steam' if n.startswith('steam') else 'etcs' if 'Etcs' in n or 'Atp' in n else 'brakes' if len(base) == 1 and re.match(r'T[A-Z]|Knorr|Ttest', n)
                 else 'components' if n.startswith('physics::') and n != 'physics::Vehicle' else 'vehicle')
        files[where].append('\n'.join(lines))
    for name, types_ in files.items():
        with open(f'{folder}/fields_{name}.inc', 'w', encoding='utf-8', newline='\n') as f:
            f.write('// SPDX-License-Identifier: MPL-2.0\n// Made by fields/generate.py: the members of the structures of the physics of MaSzyna, for reflect.h\n')
            # a structure after its bases
            f.write('\n'.join(types_) + '\n')
    print(len(order))


main()
