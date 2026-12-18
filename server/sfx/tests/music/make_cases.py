#!/usr/bin/env python3
"""Writes the zips of studioMusicDiff into cases/: a song made from the check's (dev/music_check/assets/sprite_run.zip)
with its manifest changed, files left out or replaced, and its entries stored, deflated or damaged in the
ways Java's ZipInputStream names. Each zip is one thing the reader takes or refuses; the gate holds the Rust
to the Java on each. Every case here must end the same in both: none where the Java throws an exception
other than Sfx.Failure (README.md lists those). Run it again after changing it; the zips are checked in."""

import json
import os
import struct
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SONG = os.path.join(HERE, '../../../../dev/music_check/assets/sprite_run.zip')
OUT = os.path.join(HERE, 'cases')
ORDER = ['manifest.json', 'driver.bin', 'song.bin', 'directory.bin', 'samples.bin']

# The check's driver, so that the songs share it with the check's, and the start of its song, directory and
# samples, so that the zips stay small; the manifest says where they are.
with zipfile.ZipFile(SONG) as z:
    REAL = {n: z.read(n) for n in z.namelist()}
DIRECTORY, SAMPLES, FREE = 0x0B00, 0x0C00, 0x1000
MANIFEST = json.loads(REAL['manifest.json'])
for key, address, size in [('song', 0x0800, 600), ('directory', DIRECTORY, 52), ('samples', SAMPLES, 900)]:
    MANIFEST['aram'][key].update(address=address, bytes=size)
MANIFEST['aram']['free'].update(address=FREE, bytes=0xE800 - FREE)
del MANIFEST['samples'], MANIFEST['directory']
ORIGINAL = {'manifest.json': json.dumps(MANIFEST, indent=2).encode(), 'driver.bin': REAL['driver.bin'],
            'song.bin': REAL['song.bin'][:600], 'directory.bin': REAL['directory.bin'],
            'samples.bin': REAL['samples.bin'][:900]}


class Entry:
    """One file of a zip and how its local header says it: method, flags, the fields as written."""

    def __init__(self, name, data, method=8, flag=0, descriptor=None, crc=None, size=None, csize=None,
                 extra=b''):
        self.name, self.data, self.method, self.flag = name, data, method, flag
        self.descriptor, self.extra = descriptor, extra  # descriptor: None, 'signed' or 'bare'
        self.packed = deflate(data) if method == 8 else data
        self.crc = zlib.crc32(data) if crc is None else crc
        self.size = len(data) if size is None else size
        self.csize = len(self.packed) if csize is None else csize


def deflate(data):
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    return c.compress(data) + c.flush()


def write(name, entries, before=b'', after=b'', cut=0, central=True):
    """A zip of these entries, with bytes before and after it, `cut` bytes taken off its end."""
    out = bytearray(before)
    offsets = []
    for e in entries:
        offsets.append(len(out))
        name_bytes = e.name.encode()
        fields = (0, 0, 0) if e.descriptor else (e.crc, e.csize, e.size)
        out += struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, e.flag, e.method, 0, 0x21, *fields,
                           len(name_bytes), len(e.extra))
        out += name_bytes + e.extra + e.packed
        if e.descriptor == 'signed':
            out += struct.pack('<IIII', 0x08074b50, e.crc, e.csize, e.size)
        elif e.descriptor == 'bare':
            out += struct.pack('<III', e.crc, e.csize, e.size)
    if central:
        start = len(out)
        for e, at in zip(entries, offsets):
            name_bytes = e.name.encode()
            out += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 20, 20, e.flag, e.method, 0, 0x21, e.crc,
                               e.csize, e.size, len(name_bytes), 0, 0, 0, 0, 0, at - len(before)) + name_bytes
        out += struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, len(entries), len(entries), len(out) - start,
                           start - len(before), 0)
    out += after
    if cut:
        out = out[:-cut]
    with open(os.path.join(OUT, name + '.zip'), 'wb') as f:
        f.write(out)


def song(name, manifest=None, files=None, text=None, **entry):
    """The check's song with a changed manifest (a function of its dict, or the text itself) and files
    replaced (None leaves one out), each entry made with `entry`'s arguments."""
    m = json.loads(json.dumps(MANIFEST))
    if manifest:
        manifest(m)
    data = dict(ORIGINAL)
    data['manifest.json'] = (text if text is not None else json.dumps(m, indent=2)).encode()
    for n, d in (files or {}).items():
        data[n] = d
    names = [n for n in ORDER if data.get(n) is not None] + [n for n in data if n not in ORDER and data[n] is not None]
    write(name, [Entry(n, data[n], **entry) for n in names])


def set_in(path, value):
    def change(m):
        o = m
        for k in path[:-1]:
            o = o[k]
        o[path[-1]] = value
    return change


def drop(path):
    def change(m):
        o = m
        for k in path[:-1]:
            o = o[k]
        del o[path[-1]]
    return change


def chain(*changes):
    def change(m):
        for c in changes:
            c(m)
    return change


def text_with(old, new):
    t = ORIGINAL['manifest.json'].decode()
    assert old in t, old
    return t.replace(old, new)


os.makedirs(OUT, exist_ok=True)
for f in os.listdir(OUT):
    os.remove(os.path.join(OUT, f))

# what the reader takes
song('stored', method=0)
song('descriptor', descriptor='signed', flag=8)
song('descriptor-bare', descriptor='bare', flag=8)
song('extra-field', extra=struct.pack('<HHBI', 0x5455, 5, 1, 1700000000))
song('utf8-names', flag=0x800)
song('other-files', files={'intro.wav': b'RIFF', 'notes.txt': b'hello', 'sub/driver.bin': b'x', 'more.json': b'{'})
song('port-one-point-zero', text=text_with('"portInterface": 1', '"portInterface": 1.0'))
song('port-exponent', text=text_with('"portInterface": 1', '"portInterface": 0.1e1'))
song('title-comment', set_in(['title'], 'Run */ fast'))
song('warnings', set_in(['diagnostics'], [{'severity': 'warning', 'message': 'loud'},
                                          {'severity': 'info', 'message': 'slow'}]))
song('free-narrow', set_in(['aram', 'free', 'bytes'], 10000))
song('effects-7', set_in(['voices', 'effects'], [7]))
song('effects-none', set_in(['voices', 'effects'], []))
song('effects-5-6-7', set_in(['voices', 'effects'], [5, 6, 7]))
song('effects-6', set_in(['voices', 'effects'], [6]))
song('effects-strings', set_in(['voices', 'effects'], ['7', '6']))
song('effects-cut', text=text_with('"effects": [\n      6,\n      7\n    ]',
     '"effects": [7.9, 6.5, 5e0, 0.4e1]'))
song('effects-wrapped', text=text_with('"effects": [\n      6,\n      7\n    ]',
     '"effects": [4294967303, -4294967290]'))
song('samples-split', chain(set_in(['aram', 'samples', 'bytes'], 40000), set_in(['aram', 'free', 'address'], SAMPLES + 40000),
                            set_in(['aram', 'free', 'bytes'], 4096)),
     files={'samples.bin': bytes(range(256)) * 156 + bytes(64)})
song('samples-32769', chain(set_in(['aram', 'samples', 'bytes'], 32769), set_in(['aram', 'free', 'address'], SAMPLES + 32769),
                            set_in(['aram', 'free', 'bytes'], 4096)),
     files={'samples.bin': bytes(32769)})
song('wrapping', chain(set_in(['aram', 'samples', 'address'], 2147483000), set_in(['aram', 'free', 'address'], 0x8000),
                       set_in(['aram', 'free', 'bytes'], 0)))
song('driver-other', files={'driver.bin': bytes([ORIGINAL['driver.bin'][0] ^ 1]) + ORIGINAL['driver.bin'][1:]})
write('duplicate-manifest', [Entry('manifest.json', text_with('"portInterface": 1', '"portInterface": 2').encode())]
      + [Entry(n, ORIGINAL[n]) for n in ORDER])
write('trailing', [Entry(n, ORIGINAL[n]) for n in ORDER], after=b'and some words after the zip')
write('no-central', [Entry(n, ORIGINAL[n]) for n in ORDER], central=False)
write('stored-empty-crc', [Entry(n, ORIGINAL[n]) for n in ORDER] + [Entry('empty.bin', b'', method=0, crc=7)])

# what the manifest gets wrong
song('port-2', set_in(['portInterface'], 2))
song('port-string', set_in(['portInterface'], '1'))
song('diagnostics-error', set_in(['diagnostics'], [{'severity': 'warning', 'message': 'loud'},
                                                   {'severity': 'error', 'kind': 'aramOverBudget', 'message': 'too big'},
                                                   {'severity': 'error', 'message': 'too long'}]))
song('diagnostics-severity', set_in(['diagnostics'], [{'severity': 3, 'message': 'odd'}]))
song('diagnostics-no-message', set_in(['diagnostics'], [{'severity': 'error'}]))
song('no-manifest', files={'manifest.json': None})
song('manifest-syntax', text='{ "title": "Sprite Run", }')
song('manifest-list', text='[1, 2]')
song('title-number', set_in(['title'], 7))
song('no-title', drop(['title']))
song('no-aram', drop(['aram']))
song('aram-number', set_in(['aram'], 5))
song('no-driver', files={'driver.bin': None})
song('driver-dat', set_in(['aram', 'driver', 'file'], 'driver.dat'), files={'driver.dat': ORIGINAL['driver.bin']})
song('driver-address', set_in(['aram', 'driver', 'address'], 513))
song('song-short', files={'song.bin': bytes(100)})
song('song-no-bytes', drop(['aram', 'song', 'bytes']))
song('song-wrong-address-no-bytes', chain(set_in(['aram', 'song', 'address'], 2049), drop(['aram', 'song', 'bytes'])))
song('directory-page', set_in(['aram', 'directory', 'address'], DIRECTORY + 0x10))
song('directory-65', set_in(['aram', 'directory', 'firstFree'], 65))
song('overlap', set_in(['aram', 'directory', 'address'], 0x0900))
song('free-before', set_in(['aram', 'free', 'address'], FREE - 0x100))
song('free-past', set_in(['aram', 'free', 'bytes'], 0x10001 - FREE))
song('free-negative', set_in(['aram', 'free', 'address'], -1))
song('samples-past', set_in(['aram', 'samples', 'address'], 0xFF00))
song('no-voices', drop(['voices']))

# what is not a zip, or a damaged one
with open(os.path.join(OUT, 'not-a-zip.zip'), 'w') as f:
    f.write('These are words, not a zip of Krautrecker\'s.\n')
open(os.path.join(OUT, 'empty.zip'), 'wb').close()
write('leading-garbage', [Entry(n, ORIGINAL[n]) for n in ORDER], before=b'#!/bin/sh\nexit 0\n')
write('stored-crc', [Entry('manifest.json', ORIGINAL['manifest.json'], method=0, crc=0x12345678)])
write('deflated-size', [Entry('manifest.json', ORIGINAL['manifest.json'], size=4000)])
write('deflated-csize', [Entry('manifest.json', ORIGINAL['manifest.json'], csize=99)])
write('deflated-crc', [Entry('manifest.json', ORIGINAL['manifest.json'], crc=1)])
write('descriptor-size', [Entry('manifest.json', ORIGINAL['manifest.json'], flag=8, descriptor='signed', size=4)])
write('descriptor-crc', [Entry('manifest.json', ORIGINAL['manifest.json'], flag=8, descriptor='bare', crc=0xDEADBEEF)])
write('encrypted', [Entry('manifest.json', ORIGINAL['manifest.json'], flag=1)])
write('stored-descriptor', [Entry('manifest.json', ORIGINAL['manifest.json'], method=0, flag=8, descriptor='signed')])
write('method-12', [Entry('manifest.json', ORIGINAL['manifest.json'], method=12)])
write('method-12-other', [Entry(n, ORIGINAL[n]) for n in ORDER] + [Entry('readme.txt', b'hi', method=12)])
write('stored-cut', [Entry(n, ORIGINAL[n], method=0) for n in ORDER], central=False, cut=100)
