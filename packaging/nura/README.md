# Packages for Nura

BazeletOS is a layer on Nura (formerly postmarketOS): Nura's base is used
as it is, and these two packages are added on top (ADR 0002, ADR 0011).

| Package | What it is |
| --- | --- |
| `bazeletos` | The compositor, lock screen, shell, on-screen keyboard and `authd`, built from this repository |
| `postmarketos-ui-bazeletos` | The "user interface" choice for `pmbootstrap`: depends on `bazeletos` and starts it at boot |

`cargo xtask vm` copies both into your local package tree, builds them,
builds an image and boots it in QEMU. See "Run it as an operating system"
in the top-level README.

## Not tested yet

These files were written from the Nura documentation and could not be
built: the session that wrote them had no access to the Nura and Alpine
servers. The programs themselves were tried on a real (virtual) screen in
QEMU on an Ubuntu guest. Expect to fix details here on the first real
build, in particular:

- the names of the Alpine packages in `depends` and `makedepends`;
- how the session is started at boot (`tinydm`) and how it gets the seat
  (`seatd`), in `postmarketos-ui-bazeletos`;
- whether Alpine's Rust is new enough (the workspace needs 1.97, so use
  the `edge` channel).
