# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Instanced component drawing: placements, prototype draw entries, recorded GL passes."""
from __future__ import annotations

from itertools import chain, compress as _compress

from PySide6.QtGui import QMatrix4x4, QVector2D, QVector3D, QVector4D
from PySide6.QtOpenGL import QOpenGLBuffer, QOpenGLVertexArrayObject
from core.group import Group
from core.style import effective_back_color, xray_enabled
from core.materials import material_sig as _material_sig
from views.viewport._support import (_NO_INSTANCING, _NO_BACK_TINT, GL_FLOAT,
                                     GL_LINES, GL_TRIANGLES, GL_ALWAYS,
                                     AO_FOLIAGE_BIT, GL_POLYGON_OFFSET_FILL,
                                     GL_CULL_FACE, GL_CW, GL_CCW, GL_FRONT,
                                     GL_BACK, GL_LEQUAL, GL_GREATER, GL_FALSE,
                                     GL_TRUE, _lean_instanced,
                                     _LEAN_NATIVE_REPLAY, _GlTape,
                                     _callable_proc, _TAPE_FUNCS,
                                     _InstanceBatch, _proto_wrapper,
                                     _layer_look_sig, _paint_of, _cache_ver,
                                     EDIT_REST_FADE)

#: Swaps the 0/1 bytes of a placement split (surroundings <-> subject).
_FLIP_FLAGS = bytes.maketrans(b"\x00\x01", b"\x01\x00")


class InstancingMixin:
    """Instanced component drawing: placements, prototype draw entries, recorded GL passes."""

    # ---- Instanced components (P2) ------------------------------------------
    # Component instances draw from ONE static proto VBO (local coords) plus
    # a per-instance matrix buffer (divisor 1): N hedges cost one upload and
    # one draw per proto run. Instances keep their baked chunks for picks,
    # silhouettes, selection and the drag preview; only the CONSOLIDATED
    # draw excludes them. INGETRAZO_NO_INSTANCING=1 reverts to the old path.

    def _instanced_eligible(self, g) -> bool:
        if (_NO_INSTANCING or getattr(self, "_gl_compat", False)
                or getattr(g, "xform", None) is None
                or getattr(g, "billboard", False)):
            return False
        # Not the mesh open for editing, which takes the consolidated path
        # like an open top-level group. A nested group or a container, opened,
        # keeps a matrix (its parents': see Scene._bake_container_xform), but
        # everything the instanced caches trust (the proto entry, the pool's
        # box and eligibility, the recorded passes) is keyed on the placements
        # epoch, and the epoch leaves this mesh's edits out on purpose: paint,
        # new faces and moves inside it were not drawn until it was closed.
        if g.mesh is getattr(getattr(self, "scene", None), "mesh", None):
            return False
        # A MIRRORED placement turns the prototype's triangles inside out
        # for GL (front becomes back). It used to fall back to the
        # consolidated path, one baked copy per placement — «mirrors are
        # rare», until an industrial model brought 6 203 of them, 4.2
        # million faces baked one by one (issue #158). It draws instanced
        # now, in batches of its own under a clockwise front face
        # (``_front_face``).
        return self._proto_instanceable(g.mesh, _paint_of(self, g))

    def _proto_instanceable(self, mesh, paint) -> bool:
        """Whether prototype ``mesh`` baked in container ``paint`` can be
        drawn instanced: not with translucent, back-side or glass content,
        which rides the consolidated passes."""
        # The answer is the prototype's (and its paint's), which the
        # placements epoch covers: once per prototype, not per placement
        # (64 000 calls per rebuild on the plant of #158, ~1.5 s an undo).
        epoch_of = getattr(self, "_placements_epoch", None)
        memo = None
        if epoch_of is not None:
            epoch = epoch_of()
            memo = getattr(self, "_elig_memo", None)
            if memo is None or memo[0] != epoch:
                memo = self._elig_memo = (epoch, {})
            mkey = (id(mesh), _material_sig(paint))
            hit = memo[1].get(mkey)
            if hit is not None and hit[0] is mesh:
                return hit[1]
        base = self._proto_base_chunk(mesh, paint)
        # Translucent / back-side / glass content still rides the
        # consolidated passes (they need global draw ordering).
        ok = not (base.get("tcol") or base.get("ttex")
                  or base.get("back_vcol") or base.get("back_tex")
                  or base.get("back_tcol") or base.get("back_ttex")
                  or base.get("fvcol"))
        if memo is not None:
            memo[1][mkey] = (mesh, ok)
        return ok

    def _proto_base_chunk(self, mesh, paint=None):
        """The prototype's chunk in LOCAL coordinates (the same wrapper
        ``_instance_chunk`` derives from). ``paint`` is the container
        material the variant is baked in (issue #47): a painted instance
        has its own bake of the prototype, unpainted siblings share the
        plain one."""
        return self._group_chunk(_proto_wrapper(self, mesh, paint))

    def _placements_epoch(self):
        """A signature of everything the per-frame placement passes read:
        the group tree (ids, matrices, mesh mutation serials, tags), the
        layer states, the open context and the preview. Passes that used
        to key on the scene version — which every frame of a loose-mesh
        drag bumps — key on this instead, so moving a face beside 1 300
        placements no longer re-gathers, re-signs and re-syncs them all
        (~30 ms a frame on the plaza, 2026-09-14). One walk (~2 ms),
        memoised per tick (a paint or a hover) and scene version."""
        sc = self.scene
        memo_key = (getattr(self, "_tick", 0), _cache_ver(self))
        memo = getattr(self, "_epoch_memo", None)
        if memo is not None and memo[0] == memo_key:
            return memo[1]
        # Across ticks: while the version is live (not frozen by a groups
        # preview, whose matrices move without a version bump) and none of
        # the cheap switches moved, nothing the walk reads can have changed
        # — every edit of a group goes through a command that bumps the
        # version. Orbiting a model of 21 406 placements walked them all on
        # every frame, ~55 ms (issue #158). The CONTENT version: a click
        # (a view-only bump) changes none of what the walk reads either.
        groups = sc.groups
        loose = sc.mesh
        pv = getattr(self, "_preview_groups", None) or ()
        # View switches affect both drawing and picking. The view's style and
        # layer colours also change the paint inherited by placements.
        header = (id(sc.edit_group), id(loose),
                  getattr(self, "_preview_epoch", 0), bool(pv),
                  getattr(self, "_edit_rest_mode", None),
                  bool(getattr(sc, "show_hidden_objects", False)),
                  bool(getattr(sc, "show_hidden_geometry", False)),
                  bool(getattr(sc, "hide_similar_components", False)),
                  tuple((ly.name, ly.visible, ly.locked) for ly in sc.layers),
                  _layer_look_sig(sc, self._view_style()))
        cheap = (getattr(sc, "geometry_version",
                         getattr(sc, "content_version", sc.version)),
                 len(groups), header)
        # A vertex drag (``begin_verts_preview``: a face moved inside a big
        # group) freezes the version too, but moves no placement and
        # mutates no mesh until its commit, which bumps the version: what
        # the walk reads stays what it was. Treated as frozen, every hover
        # of a Move in Group 3 of the Plaza walked its ~1 000 placements
        # again (~5.7 ms a hover, 19-11).
        live = (getattr(self, "_frozen_cache_version", None) is None
                or (getattr(self, "_verts_preview", None) is not None
                    and not pv))
        same = getattr(self, "_epoch_same", None)
        if live and same is not None and same[0] == cheap:
            self._epoch_memo = (memo_key, same[1], None)
            return same[1]

        def part(g):
            m = g.mesh
            xf = g.xform
            paint = g.material
            # The mesh open for editing IS the loose mesh: its content is
            # the version-keyed half (rebuilt per frame of a drag), not the
            # placements half — counting its serial here re-keyed every
            # cache on every drag frame (81 ms a frame instead of 56).
            serial = (getattr(m, "_mut_serial", None)
                      if m is not None and m is not loose else None)
            # ``locked`` too: the pick block lists a group as selectable or
            # not, and a padlock that did not re-key it left the group
            # movable and openable from the view.
            return (id(g), id(m), serial,
                    tuple(xf.data()) if xf is not None else None,
                    g.layer, bool(g.billboard), bool(g.hidden),
                    bool(g.locked),
                    _material_sig(paint) if paint is not None else None)

        head = len(header)
        base = getattr(self, "_epoch_frozen_base", None)
        if not live and pv and base is not None and base[0] == cheap:
            # A frozen preview (a drag): only the previewed groups can
            # move, so only their parts are made again — the walk over
            # every placement ran on every frame (21 406 of them, #158).
            # The same parts in the same order: the very same epoch.
            _, whole, movers, tops, ups, epoch = base
            changed = False
            for i, g in movers:
                entry = part(g)
                changed = changed or whole[i] != entry
                whole[i] = entry
            record = tuple(whole)
            if changed:
                epoch = hash((record, ups))
                self._epoch_frozen_base = (*base[:-1], epoch)
            self._epoch_remember(epoch, head, record, tops, ups)
            self._epoch_memo = (memo_key, epoch, None)
            self._epoch_same = None
            return epoch
        parts = list(header)
        movers: list = []
        # The slot of the container each part sits in, counted from its
        # top-level object's own slot (-1: the top-level object itself),
        # one per part after the head: what tells
        # ``_epoch_kept_placements`` a placement's whole chain of
        # containers, since a part holds no children. Counted from the
        # top-level object, a subtree that only shifted (an object deleted
        # before it) reads the same.
        # Where each top-level object's subtree sits in ``parts``: what
        # ``_epoch_kept_tops`` compares, object by object.
        flat = not any(g.children for g in groups)
        if flat:
            entries = [part(g) for g in groups]
            hist = getattr(self, "_epoch_hist", None)
            previous = next(reversed(hist.values())) if hist else None
            # A flat scene with the same ordered IDs has the same ranges
            # and no parents even if every matrix or material changed.
            if (previous is not None and previous[0] == head
                    and len(previous[1]) - head == len(entries)
                    and len(previous[2]) == len(entries)
                    and all(t[0] == entry[0]
                            for t, entry in zip(previous[2], entries))):
                tops, ups = previous[2:]
            else:
                tops = [(entry[0], i, i + 1)
                        for i, entry in enumerate(entries, head)]
                ups = (-1,) * len(entries)
            if pv:
                movers = [(top[1], g) for top, g in zip(tops, groups)
                          if top[0] in pv]
            parts.extend(entries)
        else:
            parents: list = []

            def walk_children(children, up, top):
                for child in children:
                    me = len(parts)
                    entry = part(child)
                    if entry[0] in pv:
                        movers.append((me, child))
                    parts.append(entry)
                    parents.append(up)
                    if child.children:
                        walk_children(child.children, me - top, top)

            tops = []
            for g in groups:
                start = len(parts)
                entry = part(g)
                if entry[0] in pv:
                    movers.append((start, g))
                parts.append(entry)
                parents.append(-1)
                if g.children:
                    walk_children(g.children, 0, start)
                tops.append((entry[0], start, len(parts)))
            del walk_children  # the recursive closure would retain the parts
            ups = tuple(parents)
        record = tuple(parts)
        # Reparenting can leave every row in the same order and still
        # change its inherited transform, paint and visibility.
        epoch = hash((record, ups))
        self._epoch_remember(epoch, head, record, tops, ups)
        # History keeps the immutable snapshot. A frozen preview can update
        # the original list as its movers change.
        self._epoch_frozen_base = ((cheap, parts, movers, tops, ups, epoch)
                                   if not live and pv else None)
        self._epoch_memo = (memo_key, epoch, id(groups) if flat else None)
        self._epoch_same = (cheap, epoch) if live else None
        return epoch

    #: How many past epochs keep their parts for ``_epoch_only_matrices``.
    _EPOCH_HISTORY = 4

    def _epoch_remember(self, epoch, head, parts, tops=(), ups=None) -> None:
        """Keep the parts an epoch was made of, for the few last ones —
        with the subtree of each top-level object (``tops``) and the slot
        of each part's container (``ups``)."""
        hist = getattr(self, "_epoch_hist", None)
        if hist is None:
            from collections import OrderedDict
            hist = self._epoch_hist = OrderedDict()
        hist[epoch] = (head, parts, tops, ups)
        # A new snapshot can replace a record under the same epoch number.
        # No comparison proof may outlive the snapshots it inspected.
        self._epoch_matrix_checks = None
        self._kept_tops_memo = self._kept_place_memo = None
        hist.move_to_end(epoch)
        while len(hist) > self._EPOCH_HISTORY:
            hist.popitem(last=False)

    def _flat_epoch_record(self, epoch):
        """A placement snapshot whose rows are all scene roots."""
        hist = getattr(self, "_epoch_hist", None)
        record = hist.get(epoch) if hist is not None else None
        if record is not None:
            head, parts, tops, _ups = record
            if len(tops) == len(parts) - head:
                return record
        return None

    def _flat_placement_matrices(self, epoch, groups):
        """The epoch's matrix rows for an ordered subset of flat placements."""
        record = self._flat_epoch_record(epoch)
        if record is None:                    # nested rows are local, not world
            return None
        head, parts = record[:2]
        entries = parts[head:]
        if len(groups) == len(entries):
            return (entry[3] for entry in entries)
        by_id = {entry[0]: entry[3] for entry in entries}
        return (by_id[id(g)] for g in groups)

    def _epoch_only_matrices(self, old, new=None) -> bool:
        """Whether, from placements epoch ``old`` to ``new`` (the current
        one by default), only group matrices and the preview changed — the
        same groups in the same order, with the same meshes, layers, flags
        and paints — as far as the component placements go: a plain group
        (no matrix) whose mesh no placement draws may have been edited too.
        A Move picks an object up (the preview) and puts it down (one
        matrix, or a plain group's moved vertices): the per-placement
        passes that rebuilt every placement for that (~1 s each on the
        21 406 of #158) can update the rows whose matrices moved instead.
        ``False`` when unsure."""
        if new is None:
            new = self._placements_epoch()
        if old == new:
            return True
        hist = getattr(self, "_epoch_hist", None)
        if hist is None:
            return False
        a, b = hist.get(old), hist.get(new)
        if a is None or b is None:
            return False
        checks = getattr(self, "_epoch_matrix_checks", None)
        if checks is None:
            checks = self._epoch_matrix_checks = {}
        pair = (old, new)
        result = checks.get(pair)
        if result is None:
            result = checks[pair] = self._compare_placement_matrices(a, b)
        return result

    @staticmethod
    def _compare_placement_matrices(a, b) -> bool:
        if a[0] != b[0] or len(a[1]) != len(b[1]) or a[3] != b[3]:
            return False
        head = a[0]
        pa, pb = a[1], b[1]
        # The head: context, loose mesh, preview, view switches, layers;
        # the preview's two slots (2, 3) are the caller's to handle.
        for i in range(head):
            if i not in (2, 3) and pa[i] != pb[i]:
                return False
        before, after = pa[head:], pb[head:]
        # Starting a scratch preview often changes the mask alone. Compare
        # the equal placement tuples directly without a Python row loop.
        if pb[3] and not pa[3] and before == after:
            return True
        edited = set()
        for x, y in zip(before, after):
            if x is y or x == y:
                continue
            if x[:2] != y[:2] or x[4:] != y[4:]:
                return False
            # Gaining or losing a matrix is no move: the group changes draw
            # path. A classic group made a component kept the old instanced
            # pool, which never held it, while the static pass skipped it as
            # instanced — it vanished from the view.
            if (x[3] is None) != (y[3] is None):
                return False
            if x[2] != y[2]:
                if x[3] is not None or y[3] is not None:
                    return False          # a prototype's mesh: not a move
                edited.add(x[1])
        if edited:
            tops, parents = b[2:]
            if parents is None:
                return False
            if len(tops) == len(pb) - head:
                return not any(y[1] in edited for y in after
                               if y[3] is not None)
            # A child with no local matrix can still draw through an
            # ancestor's matrix, including copies outside the edited subtree.
            for _, start, end in tops:
                for slot in range(start, end):
                    if pb[slot][1] not in edited:
                        continue
                    source = slot
                    while source >= start:
                        if pb[source][3] is not None:
                            return False
                        source = start + parents[source - head]
        return True

    def _epoch_kept_tops(self, old, new=None, ctx=False):
        """The ids of the top-level objects whose whole subtree — every
        placement in it, with its mesh, matrix, layer, flags and paint —
        reads the same in placements epoch ``old`` as in ``new`` (the
        current one by default), the rest of the scene (context, loose
        mesh, view switches, layers) being the same too; the preview's two
        slots are the caller's to handle, as in ``_epoch_only_matrices``.
        ``None`` when that cannot be told.

        Deleting, pasting or undoing either adds or takes away an object
        or two: the per-placement passes can keep the rows of every other
        object instead of making all 21 406 again (~2 s each way on the
        plant of #158).

        ``ctx``: for passes that read only what a placement IS (its mesh,
        matrix, box), not what the open context makes of it — a group
        opened or closed changes the context and the loose mesh, and they
        made all 21 406 rows again (~0.9 s each way). The objects with a
        placement of the loose mesh, old or new (the one being edited,
        every copy of a component being edited), are not kept; nor
        anything under Hide Similar Components, which hides by context."""
        if new is None:
            new = self._placements_epoch()
        memo = getattr(self, "_kept_tops_memo", None)
        if memo is not None and memo[0] == (old, new, ctx):
            return memo[1]
        hist = getattr(self, "_epoch_hist", None) or {}
        a, b = hist.get(old), hist.get(new)
        out = None
        free = (0, 1, 2, 3) if ctx else (2, 3)
        if (a is not None and b is not None and len(a) > 2 and len(b) > 2
                and a[0] == b[0]
                and all(i in free or a[1][i] == b[1][i]
                        for i in range(a[0]))):
            head = a[0]
            pa, pb = a[1], b[1]
            old_parents = a[3] if len(a) > 3 else None
            new_parents = b[3] if len(b) > 3 else None
            moved = a[0] > 1 and (pa[0] != pb[0] or pa[1] != pb[1])
            if moved and (a[0] <= 7 or pa[7] or pb[7]):
                self._kept_tops_memo = ((old, new, ctx), None)
                return None
            loose = {pa[1], pb[1]} if moved else ()
            was = {t: (s, e) for t, s, e in a[2]}
            kept = set()
            for t, s, e in b[2]:
                ab = was.get(t)
                if ab is None or ab[1] - ab[0] != e - s:
                    continue
                o = ab[0]
                if e - s > 1 and (old_parents is None or new_parents is None
                                  or old_parents[o - head:ab[1] - head]
                                  != new_parents[s - head:e - head]):
                    continue
                for k in range(s, e):
                    x, y = pa[o + k - s], pb[k]
                    if x is not y and x != y:
                        break
                    if loose and y[1] in loose:
                        break
                else:
                    kept.add(t)
            out = frozenset(kept)
        self._kept_tops_memo = ((old, new, ctx), out)
        return out

    def _epoch_kept_placements(self, old, new=None):
        """``(tops, ids)``: the top-level objects whose whole subtree reads
        the same in placements epoch ``old`` as in ``new`` (the current one
        by default), and, inside the other ones, the ids of the objects —
        nested at any depth — whose own part AND the part of every
        container above them read the same, in the same containers. The
        rest of the scene (open context, loose mesh, view switches, layers)
        must be the same too; the preview's two slots are the caller's, as
        in ``_epoch_kept_tops``. ``None`` when that cannot be told.

        Such a placement draws exactly as it did: its world matrix, tag,
        hidden state and inherited paint are all read off that chain. The
        instanced pool keeps its row, so an edit inside ONE small group —
        a paint, a hide, a tag — no longer makes again the rows of every
        sibling under the same top-level object: the plaza's planting is
        one object holding 2 843 placements, and the first frame after each
        edit rebuilt them all (issue #1411).

        Not for a change of context (a group opened or closed): what a
        placement is then depends on where it sits relative to the open
        group, and ``_epoch_kept_tops(ctx=True)`` answers that, object by
        object."""
        if new is None:
            new = self._placements_epoch()
        memo = getattr(self, "_kept_place_memo", None)
        if memo is not None and memo[0] == (old, new):
            return memo[1]
        hist = getattr(self, "_epoch_hist", None) or {}
        a, b = hist.get(old), hist.get(new)
        out = None
        if (a is not None and b is not None and len(a) > 3 and len(b) > 3
                and a[3] is not None and b[3] is not None and a[0] == b[0]
                and all(i in (2, 3) or a[1][i] == b[1][i]
                        for i in range(a[0]))):
            head = a[0]
            pa, pb, ua, ub = a[1], b[1], a[3], b[3]
            was = {t: (s, e) for t, s, e in a[2]}
            whole = set()
            gone = set(was)
            changed = []
            for t, s, e in b[2]:
                ab = was.get(t)
                if (ab is not None and ab[1] - ab[0] == e - s
                        and pa[ab[0]:ab[1]] == pb[s:e]
                        and ua[ab[0] - head:ab[1] - head]
                        == ub[s - head:e - head]):
                    whole.add(t)           # list compares: no Python loop
                    gone.discard(t)
                else:
                    changed.append((s, e))
            # Where each object of the other old subtrees sat: an object
            # can only come from one of them (a kept subtree lost nothing).
            # (its slot, its top-level object's slot)
            at: dict = {}
            for t in gone:
                s0, e0 = was[t]
                for j in range(s0, e0):
                    k = pa[j][0]
                    # Twice: not to be trusted.
                    at[k] = (-1, -1) if k in at else (j, s0)
            kept = set()
            for s, e in changed:
                same = {}
                for i in range(s, e):
                    y = pb[i]
                    j, s0 = at.get(y[0], (-1, -1))
                    if j < 0:
                        continue           # new, or not to be trusted
                    x = pa[j]
                    if x is not y and x != y:
                        continue
                    rb, ra = ub[i - head], ua[j - head]
                    if rb < 0:
                        if ra >= 0:
                            continue       # taken out of a container
                    else:
                        if ra < 0:
                            continue       # put into a container
                        up_b = s + rb
                        if not same.get(up_b):
                            continue       # its container changed
                        # The same container: the new one's old slot.
                        if at[pb[up_b][0]][0] != s0 + ra:
                            continue
                    same[i] = True
                    kept.add(y[0])
            out = (frozenset(whole), frozenset(kept))
        self._kept_place_memo = ((old, new), out)
        return out

    def _refilter(self, old_epoch, old_out, source, test, old_source=None,
                  ctx=False):
        """``[g for g in source if test(g)]`` worked out only for the
        placements of objects that changed since placements epoch
        ``old_epoch``, whose answer was ``old_out``: an unchanged object's
        placements are in it exactly when they were. ``old_source``: the
        ids the old answer was taken from, when not every placement.
        ``None`` when ``_epoch_kept_tops`` cannot tell; ``ctx`` as there,
        for a ``test`` that reads what a placement is, not the context."""
        kept = self._epoch_kept_tops(old_epoch, ctx=ctx)
        if kept is None:
            return None
        was = {id(g) for g in old_out}
        top_of = self._placement_top
        if old_source is not None:
            src = set(old_source)
            return [g for g in source
                    if (id(g) in was if top_of(g) in kept and id(g) in src
                        else test(g))]
        return [g for g in source
                if (id(g) in was if top_of(g) in kept else test(g))]

    def _placement_top(self, g):
        """The id of the top-level object placement ``g`` belongs to (the
        one ``_placements`` expanded it from)."""
        tops = getattr(self, "_placement_tops", None)
        return tops.get(id(g), id(g)) if tops else id(g)

    def _placements(self):
        """``scene.groups`` with every nested placement expanded into a proxy
        group carrying its composed world matrix.

        Drawing and picking want one entry per PLACEMENT — each renders its
        own prototype through its own matrix, which is the whole point of
        keeping a component's internal sharing. The USER wants one entry per
        top-level object. The proxies bridge that: they look exactly like
        ordinary component instances, so no draw or pick path needs a special
        case, and ``owner`` maps a hit back to the group in ``scene.groups``.

        Proxies are cached per child object and mutated in place: a fresh
        object per frame would miss ``_instance_chunk``'s cache (keyed on
        ``id(group)``) and re-transform every instance's arrays every frame.
        A scene with no nested placements returns ``scene.groups`` itself."""
        groups = self.scene.groups
        ctx = self.scene.edit_group
        # The expansion only changes with the placements (their matrices
        # included, in the epoch): rebuilt twice a frame it cost ~65 ms on
        # a model of 21 406 placements (issue #158).
        epoch_of = getattr(self, "_placements_epoch", None)
        earlier_epoch = getattr(self, "_epoch_memo", None)
        key = (epoch_of(), id(groups), len(groups)) if epoch_of else None
        memo = getattr(self, "_placements_memo", None)
        if key is not None and memo is not None and memo[0] == key:
            return memo[1]
        anidado = ctx is not None and getattr(ctx, "children", None)
        latest_epoch = getattr(self, "_epoch_memo", None)
        # A full walk just checked these roots. On a cache hit (or a
        # viewport without a placement epoch), inspect them here as before.
        flat = (key is not None and latest_epoch is not earlier_epoch
                and latest_epoch is not None and latest_epoch[1:] == key[:2])
        if not anidado and (flat
                           or not any(getattr(g, "children", None) for g in groups)):
            self._placements_memo = (key, groups)
            return groups                      # unchanged for flat scenes
        cache = getattr(self, "_placement_proxies", None)
        if cache is None:
            cache = self._placement_proxies = {}
        out: list = []
        # Proxies are pinned while a preview is running: the movers' ids are
        # what the draw passes skip on, and dropping one mid-drag would make
        # a fresh object (chunk cache miss) that the preview no longer knows.
        seen = None if getattr(self, "_preview_groups", None) else set()
        for g in groups:
            self._expand_placements(g, out, seen)
        if seen is not None and len(cache) > len(seen):
            tops = getattr(self, "_placement_tops", None) or {}
            for k in [k for k in cache if k not in seen]:
                gone = cache.pop(k, None)
                if gone is not None:
                    tops.pop(id(gone), None)
        self._placements_memo = (key, out)
        return out

    def _expand_placements(self, group, out=None, seen=None, above=None):
        """``group`` followed by its nested placements, as stable proxies.

        Used both for the whole scene (``_placements``) and for ONE group's
        subtree — a caller that used to treat a group as "its mesh" has to
        take the subtree instead, or a component drags an empty ghost while
        its children sit frozen at the old spot. ``above`` is the paint
        ``group`` sits in, when it is not a top-level object."""
        if out is None:
            out = []
        cache = getattr(self, "_placement_proxies", None)
        if cache is None:
            cache = self._placement_proxies = {}
        out.append(group)
        kids = getattr(group, "children", None)
        if not kids:
            return out
        tops = getattr(self, "_placement_tops", None)
        if tops is None:
            tops = self._placement_tops = {}
        layer_state = self.scene._layer_state
        vis, locked = layer_state(group)
        forced = group.layer if (not vis or locked) else None

        ctx = self.scene.edit_group
        root_id = id(group)
        mark_seen = seen.add if seen is not None else None

        def walk(node, world, dentro=None, hidden=False, forced=forced,
                 inherited=None, paint=None):
            """``dentro`` = the first-level child of the open context this
            subtree hangs from, or ``None`` outside it. ``paint`` = the
            nearest painted container above the subtree.

            INSIDE a group its children are the first-class objects: `owner`
            points at the child, so a click selects the bench and not the
            plaza, and `context` marks them as the subject so the draw
            passes do not fade the very thing being edited. It has to work
            at ANY depth — entering a group inside a group is the whole
            point (Marco, 2026-09-11: «eso igual debe ser para grupos
            anidados»).
            """
            at_context = node is ctx
            parent_layer = inherited or node.layer
            for child in node.children:
                local = child.xform
                m = (local if world is None
                     else (world * local if local is not None else world))
                child_id = id(child)
                proxy = cache.get(child_id)
                if proxy is None:
                    proxy = cache[child_id] = Group(child.mesh, name=child.name)
                if mark_seen is not None:
                    mark_seen(child_id)
                tops[id(proxy)] = root_id
                proxy.mesh = child.mesh
                # A nested entity with no tag of its own inherits the
                # nearest tag above it (the .skp convention); and when a tag
                # above is hidden or locked the whole instance goes with it,
                # whatever its children are tagged — at ANY depth, not only
                # below the top-level object: a hidden group two levels down
                # left its own children on screen.
                proxy.layer = forced or child.layer or parent_layer
                proxy.billboard = child.billboard
                proxy.images = child.images
                # Hide on an object takes its whole subtree along, and a
                # hidden child stays hidden inside a visible parent.
                proxy.hidden = hidden or bool(child.hidden)
                # An unpainted piece wears the nearest painted container
                # above it, at any depth and whatever is open (#1101):
                # reading it off ``owner`` — the object a click selects —
                # made it follow the open group instead.
                proxy.material = getattr(child, "material", None) or paint
                if child is ctx or at_context:
                    # The group being edited, reached as a nested placement:
                    # it is the SUBJECT, not surroundings. Comparing by
                    # identity against `scene.edit_group` misses here, because
                    # what the draw list holds is this proxy.
                    proxy.owner, proxy.context = child, ctx
                elif dentro is not None:
                    proxy.owner, proxy.context = dentro, ctx
                else:
                    proxy.owner, proxy.context = group, None
                proxy.xform = m
                out.append(proxy)
                if child.children:
                    kid_forced = forced
                    if kid_forced is None and proxy.layer:
                        k_vis, k_locked = layer_state(proxy)
                        if not k_vis or k_locked:
                            kid_forced = proxy.layer
                    walk(child, m,
                         child if at_context else dentro,
                         proxy.hidden, kid_forced, proxy.layer, proxy.material)

        walk(group, getattr(group, "xform", None), hidden=bool(group.hidden),
             paint=getattr(group, "material", None) or above)
        del walk  # break the closure's cycle so it releases its references
        return out

    def prepare_drawing(self, progress=None) -> None:
        """Build the drawing data of every group and prototype now, with
        ``progress(fraction, text)`` called a few times a second — what the
        first paint would otherwise do in one go: 55 s on a model of 21 406
        placements, long enough for the desktop to call FORMO · 方墨 «not
        responding» (Marco, 01-10, #158). Pure NumPy, no GL needed."""
        import time
        groups = self._placements()
        n = max(1, len(groups))
        from views import array_bake
        array_bake.prefetch(g.mesh for g in groups)
        painted = []
        for i, g in enumerate(groups):
            if not getattr(g, "billboard", False):
                paint = _paint_of(self, g)
                painted.append((i, g, paint, _material_sig(paint)))
        array_bake.prebake(self, ((g.mesh, paint, msig)
                                  for _, g, paint, msig in painted))
        last = time.monotonic()
        done: set = set()
        for i, g, paint, msig in painted:
            try:
                if getattr(g, "xform", None) is not None:
                    key = (id(g.mesh), msig)
                    if key not in done:
                        done.add(key)
                        self._proto_base_chunk(g.mesh, paint)
                    if not self._instanced_eligible(g):
                        self._group_chunk(g)
                else:
                    self._group_chunk(g)
            except Exception:                  # noqa: BLE001 - paint retries
                pass
            if progress is not None:
                now = time.monotonic()
                if now - last > 0.25:
                    progress(i / n, "Preparing the drawing…")
                    last = now
        self._prebaked = None                # those no placement asked for

    def _placement_bbox(self, g):
        """World AABB of an instanced placement from its PROTOTYPE's local
        box and the placement matrix — eight corners, no bake. Reading it
        off ``_group_chunk(g)`` baked the whole placement to world
        coordinates only to take its box: on the model of issue #158 that
        was 21 000 baked copies of geometry the instanced pass never uses."""
        return self._placement_frame(g)[0]

    @staticmethod
    def _placement_box_corners(box):
        if not box:
            return ()
        (x0, y0, z0), (x1, y1, z1) = box
        return tuple(QVector3D(x, y, z)
                     for x in (x0, x1) for y in (y0, y1) for z in (z0, z1))

    def _can_prepare_placement_frames(self):
        if self.scene.edit_group is not None or getattr(self, "_verts_preview", None):
            return False
        from views.viewport import Viewport, _PLACEMENT_FRAME_METHODS
        if type(self) is not Viewport:
            return False
        methods = (self._placement_bbox, self._placement_frame,
                   self._proto_base_chunk, self._group_chunk)
        return all(getattr(bound, "__func__", None) is stock
                   for bound, stock in zip(methods, _PLACEMENT_FRAME_METHODS))

    _PLACEMENT_FRAME_MEMO_LIMIT = 256

    def _prepared_placement_frame(self, g, prepared):
        """The current bake and its local corners, shared for one pool update."""
        if type(g) is not Group or (g.owner is not None and type(g.owner) is not Group):
            return None
        owner = g.owner
        material = g.material or (owner.material if owner is not None else None)
        layer = g.layer or (owner.layer if owner is not None else None)
        if layer is not None and type(layer) is not str:
            return None
        signature = (id(g.mesh), _material_sig(material), layer)
        hit = prepared.get(signature)
        if hit is not None or len(prepared) >= self._PLACEMENT_FRAME_MEMO_LIMIT:
            return hit
        # Resolve the paint in the current view, including style overlays.
        base = self._proto_base_chunk(g.mesh, _paint_of(self, g))
        corners = self._placement_box_corners(base.get("bbox"))
        bounds = corners[0].toTuple() + corners[-1].toTuple() if corners else None
        hit = (base.get("uid"), base.get("rev"), corners, bounds)
        prepared[signature] = hit
        return hit

    def _placement_frame(self, g, prepared=None, box=None, matrix_data=None):
        """``(world bbox, inverse matrix)`` of an instanced placement,
        cached per placement and keyed on its matrix and its prototype's
        bake: the silhouette pass asks for both for every placement at up
        to 12 Hz, and working them out in Python each time cost ~7 ms a
        pass on the plaza's 1 359 placements (release check, 30-09)."""
        if prepared is None:
            base = self._proto_base_chunk(g.mesh, _paint_of(self, g))
            uid, rev = base.get("uid"), base.get("rev")
        else:
            uid, rev, corners, _bounds = prepared
        m = g.xform
        key = (uid, rev, tuple(m.data()) if matrix_data is None else matrix_data)
        cache = getattr(self, "_placement_frames", None)
        if cache is None:
            cache = self._placement_frames = {}
        hit = cache.get(id(g))
        if hit is not None and hit[0] == key:
            return hit[1]
        if prepared is None:
            corners = self._placement_box_corners(base.get("bbox"))
        if box is None and corners:
            points = map(m.map, corners)
            if type(m) is QMatrix4x4:
                axes = tuple(zip(*map(QVector3D.toTuple, points)))
            else:
                axes = tuple(zip(*((p.x(), p.y(), p.z()) for p in points)))
            box = (tuple(map(min, axes)), tuple(map(max, axes)))
        inv, ok = m.inverted()
        pool = getattr(self, "_inst_pool", None)
        if len(cache) > 4 * max(64, len(pool[1]) if pool else 0):
            cache.clear()                  # ids of placements long gone
        val = (box, inv if ok else None)
        cache[id(g)] = (key, val)
        return val

    def _batch_moved_boxes(self, pool, rows, matrices, prepared, kernel):
        """Try native world bounds, keeping the Qt corners for rejected rows."""
        import numpy as np
        groups, codes, protos = pool[1], pool[4], pool[5]
        unknown = (np.nan,) * 6
        local_frames, bounds = [], []
        for i in rows:
            g = groups[i]
            if (g.xform.determinant() < 0.0) != protos[int(codes[i])][2]:
                return None
            local = self._prepared_placement_frame(g, prepared)
            local_frames.append(local)
            bounds.append(local[3] if (local is not None and local[3] is not None
                                       and type(g.xform) is QMatrix4x4) else unknown)
        boxes, supported = kernel(np.asarray(bounds, dtype=np.float32), matrices)
        return local_frames, boxes.tolist(), supported.tolist()

    def _batch_pool_boxes(self, groups, rows, codes, protos, matrices, matrix_data):
        """World bounds for newly added pool rows, in their placement order."""
        from core import _native
        import numpy as np

        kernel = _native.qt_world_boxes()
        if kernel is None:
            return None
        unknown = (np.nan,) * 6
        local = {}
        bounds = []
        for i in rows:
            code = codes[i]
            if code not in local:
                mesh, paint, _mirrored = protos[code]
                base = self._proto_base_chunk(mesh, paint)
                box = base.get("bbox")
                local[code] = (base.get("uid"), base.get("rev"),
                               box[0] + box[1] if box else unknown)
            bounds.append(local[code][2] if type(groups[i].xform) is QMatrix4x4
                          else unknown)
        boxes, supported = kernel(np.asarray(bounds, dtype=np.float32), matrices)
        cache = getattr(self, "_placement_frames", None)
        if cache is None or len(cache) + len(rows) > 4 * max(64, len(groups)):
            cache = self._placement_frames = {}
        result = []
        for i, data, vec, ok in zip(rows, matrix_data, boxes.tolist(), supported.tolist()):
            g = groups[i]
            if not ok:
                result.append(self._placement_bbox(g))
                continue
            uid, rev, _ = local[codes[i]]
            box = tuple(vec[:3]), tuple(vec[3:])
            inv, invertible = g.xform.inverted()
            cache[id(g)] = ((uid, rev, data), (box, inv if invertible else None))
            result.append(box)
        return result

    def _front_face(self, mirrored: bool) -> None:
        """Clockwise front faces for a MIRRORED batch — the mirror flips the
        winding of every prototype triangle, and GL decides front and back
        (``gl_FrontFacing``, the culled back-tint pass) by winding."""
        self._gl.glFrontFace(GL_CW if mirrored else GL_CCW)

    def _gather_instanced(self):
        """Visible, eligible instances grouped by prototype mesh — computed
        once per frame (faces pass), reused by the edges pass. Instances are
        frustum-culled by their baked chunk's world AABB.

        WHICH placements are eligible changes only with the scene; only the
        frustum test is per frame. Keeping a component's internal sharing
        multiplied the candidates (89 groups -> 411 placements on Marco's
        pool) and re-deriving eligibility every frame cost 2.5 ms of pure
        Python per zoom notch against 0.4 ms before — the wheel felt heavier.
        The pool is cached per scene version and the cull is one NumPy pass
        over every box at once."""
        import numpy as np
        pv = getattr(self, "_preview_groups", None) or ()
        planes = getattr(self, "_frame_planes", None)
        # The previewed placements are masked out below, not left out of
        # the pool: it then lasts while a Move picks an object up, and when
        # it puts it down only that one's row moves (_inst_pool_moved) —
        # each was a new pool, ~0.9 s on the plant of #158. Nor does the
        # frozen preview key it: what the pool holds is the epoch's.
        key = (self._placements_epoch(), id(self.scene.mesh))
        pool = getattr(self, "_inst_pool", None)
        if pool is not None and pool[0] != key:
            moved = self._inst_pool_moved(pool, key)
            pool = self._inst_pool = (moved if moved is not None
                                      else self._inst_pool_build(key, pool))
        if pool is None or pool[0] != key:
            pool = self._inst_pool = self._inst_pool_build(key)
        _k, groups, lo, hi, codes_a, protos, mats, by_code = pool
        bounds_memo = getattr(self, "_inst_bounds_memo", None)
        if bounds_memo is not None and bounds_memo[0] is not pool:
            old_pool, bounds = bounds_memo
            bounds_memo = self._inst_bounds_memo = (
                (pool, bounds) if old_pool[2] is lo and old_pool[3] is hi
                else None)
        out: dict = {}
        if not len(groups):
            self._frame_instanced = out
            return out
        if planes is None:
            keep = np.ones(len(groups), dtype=bool)
        else:
            if bounds_memo is None:
                bounds_memo = self._inst_bounds_memo = (
                    pool, self._finite_instance_bounds(lo, hi))
            bounds = bounds_memo[1]
            keep = self._cull_instance_bounds(bounds, planes)
            diameters = self._instance_pixel_diameters(pool)
            known_diameters = np.isfinite(diameters)
            keep &= ~(known_diameters & (diameters < self._INST_MIN_PX))
        previewed = self._inst_pool_previewed(groups, pv) if pv else None
        if previewed is not None:
            keep &= ~previewed
        # One pool per (prototype, container paint): a painted instance
        # (issue #47) draws its own bake of the prototype, not the plain
        # one its siblings share — pooled by mesh alone it kept showing
        # unpainted from outside while its inside (the loose bake) was
        # painted (Marco, 2026-09-21, bench test 21).
        # The same placements in view as last frame (an orbit mostly keeps
        # them): the same batches, so the matrix buffers need no look.
        memos = getattr(self, "_inst_frame_memo", None)
        if memos is None:
            memos = self._inst_frame_memo = {}
        last = memos.get(planes is None)       # the camera's, the shadows'
        pvkey = frozenset(pv)
        if last is not None and last[3] != pvkey:
            last = None           # its batches still hold what is picked up
        if (last is not None and last[0] is pool
                and np.array_equal(last[1], keep)):
            self._frame_instanced = last[2]
            return last[2]
        if planes is not None and len(planes) == 6:
            # An orbit brings a few placements in or out of view on almost
            # every frame, and each change re-recorded the whole instanced
            # pass in Python: ~70 ms a frame close to the plant of #158,
            # 3 800 prototypes. So the batches drawn are a SUPERSET of what
            # is in view — the frustum widened, the pixel floor halved —
            # kept while what is in view stays inside them and they hold
            # no more than _INST_SUPERSET_MAX times as many placements. What is drawn beyond
            # the view is clipped; nothing on screen changes.
            if (last is not None and last[0] is pool
                    and not (keep & ~last[1]).any()
                    and int(last[1].sum()) <= self._INST_SUPERSET_MAX * int(keep.sum()) + 64):
                self._frame_instanced = last[2]
                return last[2]
            keep = self._cull_instance_bounds(
                bounds, self._widened_planes(planes, self._INST_VIEW_MARGIN))
            keep &= ~(known_diameters & (diameters < self._INST_MIN_PX * 0.5))
            if previewed is not None:
                keep &= ~previewed
        # The kept placements of each pool, in placement order, the pools
        # in the order their first kept placement comes (the face-by-face
        # dict this replaces filled them so).
        kept = by_code[keep[by_code]]
        if not len(kept):
            self._frame_instanced = out
            return out
        kc = codes_a[kept]
        cuts = np.flatnonzero(kc[1:] != kc[:-1]) + 1
        starts = np.concatenate([[0], cuts])
        ends = np.concatenate([cuts, [len(kept)]])
        order = np.argsort(kept[starts], kind="stable")
        starts = starts[order]
        codes = kc[starts].tolist()
        visible = groups[kept].tolist()
        for start, end, code in zip(starts.tolist(), ends[order].tolist(), codes):
            mesh, paint, mirrored = protos[code]
            batch = _InstanceBatch(visible[start:end])
            batch.idx = kept[start:end]
            batch.mats = mats
            out[(id(mesh), _material_sig(paint), mirrored)] = (
                mesh, paint, batch, mirrored)
        memos[planes is None] = (pool, keep, out, pvkey)
        self._frame_instanced = out
        return out

    def _inst_pool_build(self, key, old=None):
        """The instanced pool for ``key``: every visible, eligible
        placement with its box, its batch (prototype, container paint,
        mirror) and its matrix. With the ``old`` pool, the rows of the
        placements ``_epoch_kept_placements`` finds unchanged — or, across
        a change of context, of the objects ``_epoch_kept_tops`` does — are
        taken from it, not worked out again: the same pool, row for row, as
        one made afresh (a Delete or a Paste beside 21 406 placements,
        #158; an edit inside one of 2 843 nested groups, #1411)."""
        import numpy as np
        kept = place = None
        if old is not None:
            both = self._epoch_kept_placements(old[0][0], key[0])
            if both is not None:
                kept, place = both
            else:
                kept = self._epoch_kept_tops(old[0][0], key[0], ctx=True)
        row = {}
        src = None
        if place:
            # A nested placement is a proxy: its part is its source
            # object's (the key ``_expand_placements`` caches it under).
            src = {id(p): k for k, p in
                   (getattr(self, "_placement_proxies", None) or {}).items()}
        if kept or place:
            _k, o_groups, o_lo, o_hi, o_codes, o_protos, o_mats, _b = old
            row = {id(g): i for i, g in enumerate(o_groups)}
            o_pk = [(id(m), _material_sig(p), mir) for m, p, mir in o_protos]
            o_live: dict = {}
        placements = self._placements()
        # The static pass already checked these same placements this frame.
        static = getattr(self, "_static_groups_memo", None)
        classified = (not row and static is not None and len(static) > 4
                      and static[4] is not None
                      and static[0] == key[0] and static[2] is self.scene.mesh
                      and static[1] == tuple(map(id, placements)))
        if classified:
            placements = static[4]
        top_of = self._placement_top
        groups: list = []
        source_rows: list = []            # the old row's index, or -1
        codes: list = []
        protos: list = []                 # code → (mesh, paint, mirrored)
        code_of: dict = {}
        for g in placements:
            i = None
            if kept and top_of(g) in kept:
                i = row.get(id(g))
            elif place and src.get(id(g), id(g)) in place:
                i = row.get(id(g))
                # Its prototype still draws instanced? A material edited
                # in the same step can make it translucent without a new
                # mesh serial: asked once per prototype, not per placement
                # — as the whole row was, before it was kept (#1411).
                if i is not None:
                    c = int(o_codes[i])
                    live = o_live.get(c)
                    if live is None:
                        m, p, _mir = o_protos[c]
                        live = o_live[c] = self._proto_instanceable(m, p)
                    if not live:
                        i = None
            if i is not None:
                # Unchanged: the very row it had. One that had none (hidden,
                # not instanced — or a proxy made anew) is asked again below.
                pk = o_pk[int(o_codes[i])]
                c = code_of.get(pk)
                if c is None:
                    c = code_of[pk] = len(protos)
                    protos.append(o_protos[int(o_codes[i])])
                groups.append(g)
                source_rows.append(i)
                codes.append(c)
                continue
            if not classified and (not self.scene.entity_visible(g)
                                   or not self._instanced_eligible(g)):
                continue
            groups.append(g)
            source_rows.append(-1)
            # Which pool (prototype, container paint, mirror) it draws
            # in, and its matrix: fixed while the placements are, so
            # not worked out again per frame (#158: 21 406 placements).
            paint = _paint_of(self, g)
            mirrored = g.xform.determinant() < 0.0
            pk = (id(g.mesh), _material_sig(paint), mirrored)
            c = code_of.get(pk)
            if c is None:
                c = code_of[pk] = len(protos)
                protos.append((g.mesh, paint, mirrored))
            codes.append(c)
        n = len(groups)
        lo = np.empty((n, 3), dtype=np.float64)
        hi = np.empty((n, 3), dtype=np.float64)
        mats = np.empty((n, 16), dtype=np.float32)
        if row:
            src = np.asarray(source_rows, dtype=np.int64)
            old_at = np.flatnonzero(src >= 0)
            lo[old_at] = o_lo[src[old_at]]
            hi[old_at] = o_hi[src[old_at]]
            mats[old_at] = o_mats[src[old_at]]
            new_rows = np.flatnonzero(src < 0).tolist()
        else:
            new_rows = range(n)
        if new_rows:
            data = [tuple(groups[j].xform.data()) for j in new_rows]
            matrices = np.asarray(data, dtype=np.float32)
            mats[new_rows] = matrices
            boxes = None
            if (len(new_rows) >= 64 and
                    getattr(self, "_can_prepare_placement_frames", lambda: False)()):
                boxes = self._batch_pool_boxes(groups, new_rows, codes, protos,
                                               matrices, data)
            if boxes is None:
                boxes = [self._placement_bbox(groups[j]) for j in new_rows]
            # Unknown extents always draw.
            lo[new_rows] = [b[0] if b else (-np.inf,) * 3 for b in boxes]
            hi[new_rows] = [b[1] if b else (np.inf,) * 3 for b in boxes]
        codes_a = np.asarray(codes, dtype=np.int64)
        by_code = np.argsort(codes_a, kind="stable")
        # Gather the visible placement objects by array index when batching.
        groups_a = np.fromiter(groups, dtype=object, count=n)
        # Keep the row IDs with this placement array. Switching the preview
        # or updating matrices leaves the array and its row order in place.
        ids = np.fromiter(map(id, groups), dtype=np.uintp, count=n)
        self._inst_pv_memo = (groups_a, ids, None, None)
        return (key, groups_a, lo, hi, codes_a, protos, mats, by_code)

    def _inst_pool_previewed(self, groups, pv):
        """Mask of the pool's placements a preview draws instead."""
        import numpy as np
        memo = getattr(self, "_inst_pv_memo", None)
        if memo is None or memo[0] is not groups:
            ids = np.fromiter(map(id, groups), dtype=np.uintp, count=len(groups))
            memo = (groups, ids, None, None)
        if memo[2] != pv:
            ids = memo[1]
            selected = np.fromiter(pv, dtype=np.uintp, count=len(pv))
            memo = self._inst_pv_memo = (groups, ids, frozenset(pv),
                                         np.isin(ids, selected))
        return memo[3]

    def _inst_pool_moved(self, pool, key):
        """The instanced pool ``pool`` brought up to ``key`` when only
        placement matrices changed in between: the rows that moved get
        their matrix and box again. ``None`` when it cannot be (anything
        else changed, or a placement turned into its mirror image, which
        draws in another batch)."""
        import numpy as np
        old = pool[0]
        if old[1:] != key[1:] or not self._epoch_only_matrices(old[0], key[0]):
            return None
        _k, groups, lo, hi, codes_a, protos, mats, by_code = pool
        if not len(groups):
            return (key,) + tuple(pool[1:])
        hist = getattr(self, "_epoch_hist", None) or {}
        previous, current = hist.get(old[0]), hist.get(key[0])
        if previous is None or current is None:
            return None
        rows = self._flat_placement_matrices(key[0], groups)
        nested = rows is None
        if nested:
            if current[2:] != previous[2:]:
                return None
            # Epoch entries hold local transforms. Refresh nested proxies
            # before reading their composed world matrices.
            self._placements()
            rows = (g.xform.data() for g in groups)
        # Pack the rows in one pass without holding all the world matrix
        # tuples returned by Qt at once.
        now = np.fromiter(chain.from_iterable(rows), dtype=np.float32,
                          count=16 * len(groups)).reshape(-1, 16)
        # Unchanged matrices and boxes can serve the new epoch. Compare
        # bits for signed zeros and still update NaN rows as below, where
        # NaN compares unequal even to itself.
        if (np.array_equal(now.view(np.uint32), mats.view(np.uint32))
                and not np.isnan(now).any()):
            return (key, *pool[1:])
        moved = np.flatnonzero((now != mats).any(axis=1))
        if len(moved):
            lo, hi = lo.copy(), hi.copy()
        prepared = ({} if len(moved) >= 64 and self._can_prepare_placement_frames()
                    else None)
        indices = moved.tolist()
        local_frames = None
        # Nested rows came from the live world transforms used by the frame
        # cache. Flat rows may still reflect a same-tick epoch snapshot.
        if prepared is not None and nested:
            from core import _native
            kernel = _native.qt_world_boxes()
            if kernel is not None:
                batch = self._batch_moved_boxes(pool, indices, now[moved],
                                               prepared, kernel)
                if batch is None:
                    return None  # a placement changed its winding batch
                local_frames, boxes, supported = batch
        low_rows, high_rows = ([], []) if prepared is not None else (None, None)
        for row, i in enumerate(indices):
            g = groups[i]
            world = None
            if local_frames is None:
                if (g.xform.determinant() < 0.0) != protos[int(codes_a[i])][2]:
                    return None
                local = (self._prepared_placement_frame(g, prepared)
                         if prepared is not None else None)
            else:
                local = local_frames[row]
                if supported[row]:
                    world = (tuple(boxes[row][:3]), tuple(boxes[row][3:]))
            box = (self._placement_frame(g, local, world)[0]
                   if local is not None else self._placement_bbox(g))
            low, high = box or ((-np.inf,) * 3, (np.inf,) * 3)
            if low_rows is None:
                lo[i], hi[i] = low, high
            else:
                low_rows.append(low)
                high_rows.append(high)
        if low_rows is not None:
            lo[moved], hi[moved] = low_rows, high_rows
        return (key, groups, lo, hi, codes_a, protos, now, by_code)

    #: How far past the view the instanced batches reach, as a fraction of
    #: its width and height, so an orbit keeps drawing the same ones
    #: (_gather_instanced).
    _INST_VIEW_MARGIN = 0.25
    #: ... and while they hold at most this many times what is in view.
    _INST_SUPERSET_MAX = 4

    @staticmethod
    def _widened_planes(planes, frac):
        """The six planes of ``_frustum_planes`` with the four sides moved
        out by ``frac`` of the view on each side — the clip test |x|, |y|
        ≤ w becomes ≤ (1 + 2·frac)·w — and no near plane (what is behind
        the eye is clipped anyway)."""
        # Each side is r3 ± row: half the sum of a pair is r3 itself.
        r3 = [(a + b) * 0.5 for a, b in zip(planes[0], planes[1])]
        k = 2.0 * frac
        out = [tuple(c + k * r for c, r in zip(pl, r3)) for pl in planes[:4]]
        out.append(planes[5])                                       # far
        return out

    @staticmethod
    def _instances_in_frustum(lo, hi, planes, margin=0.0):
        """Mask of the boxes ``lo``/``hi`` not wholly outside one of the
        frustum ``planes`` — moved ``margin`` world units outward.

        A box whose bounds are not finite is always kept: ±inf is what a
        placement with no known extent is stored as, a NaN can creep into
        a huge model's coordinates, and neither can be proven outside —
        the rule ``_bounding_spheres`` and ``_visible_spans`` already
        keep for unknown extents. Running the products on them anyway
        multiplied inf by a zero plane component (``invalid value
        encountered in multiply``, issue #952) and let the NaN comparison
        drop the box."""
        bounds = InstancingMixin._finite_instance_bounds(lo, hi)
        return InstancingMixin._cull_instance_bounds(bounds, planes, margin)

    @staticmethod
    def _finite_instance_bounds(lo, hi):
        """Prepare known box rows once for each version of the pool."""
        import numpy as np
        lo, hi = np.asarray(lo), np.asarray(hi)
        count = len(lo)
        if not count:
            return count, lo, hi, None
        finite = np.isfinite(lo) & np.isfinite(hi)
        if finite.all():
            return count, lo, hi, None
        idx = np.flatnonzero(finite.all(axis=1))
        return count, lo[idx], hi[idx], idx

    @staticmethod
    def _cull_instance_bounds(bounds, planes, margin=0.0):
        import numpy as np
        count, lo, hi, idx = bounds
        keep = np.ones(count, dtype=bool)
        if not len(lo):
            return keep
        fkeep = keep if idx is None else np.ones(len(idx), dtype=bool)
        # Same p-vertex test as ``_aabb_visible``, all boxes at once — a
        # plane at a time on the box columns (the (planes, boxes, 3) array
        # it used to build was most of a frame's gather, #158); the same
        # products and sums, in the same order.
        for pl in planes:
            nx, ny, nz, d = (float(c) for c in pl)
            if margin:
                d += margin * (nx * nx + ny * ny + nz * nz) ** 0.5
            px = hi[:, 0] if nx >= 0.0 else lo[:, 0]
            py = hi[:, 1] if ny >= 0.0 else lo[:, 1]
            pz = hi[:, 2] if nz >= 0.0 else lo[:, 2]
            fkeep &= ((px * nx + py * ny) + pz * nz) + d >= 0.0
        if idx is not None:
            keep[idx] = fkeep
        return keep

    #: An instance whose bounding sphere spans less than this many
    #: framebuffer pixels is not drawn (the camera's frame only).
    _INST_MIN_PX = 1.0

    def _instance_pixel_diameters(self, pool):
        """Bounding-sphere diameters of the pool in framebuffer pixels.

        From the whole plant of #158, 70 % of the instanced faces belonged
        to placements under a pixel — bolts and fittings a hundred metres
        off — and the GPU spent two thirds of every orbit frame on them.
        The sphere is the box's (its half diagonal), so the test only ever
        errs toward drawing; a box that reaches the eye plane always draws."""
        memo = getattr(self, "_inst_sphere_memo", None)
        if memo is None or memo[0] is not pool:
            lo, hi = pool[2:4]
            if memo is not None and memo[0][2] is lo and memo[0][3] is hi:
                spheres = memo[1:]
            else:
                spheres = self._bounding_spheres(lo, hi)
            memo = self._inst_sphere_memo = (
                pool, *spheres)
        return self._sphere_pixel_diameters(memo[1], memo[2])

    @staticmethod
    def _bounding_spheres(lo, hi):
        """Centres and radii of boxes ``lo``/``hi``; a box with an unknown
        (infinite) extent gets an infinite radius: it is never «small»."""
        import numpy as np
        with np.errstate(invalid="ignore"):
            ctr = (lo + hi) * 0.5
            rad = np.linalg.norm(hi - lo, axis=1) * 0.5
        known = np.isfinite(ctr).all(axis=1) & np.isfinite(rad)
        return np.where(known[:, None], ctr, 0.0), np.where(known, rad, np.inf)

    def _spheres_below_a_pixel(self, ctr, rad, floor=None):
        """Mask of the spheres that span under ``floor`` (by default
        ``_INST_MIN_PX``) framebuffer pixels across on this frame."""
        import numpy as np
        px = self._sphere_pixel_diameters(ctr, rad)
        if floor is None:
            floor = self._INST_MIN_PX
        return np.isfinite(px) & (px < floor)

    def _sphere_pixel_diameters(self, ctr, rad):
        """Projected sphere diameters using the nearest depth in perspective."""
        import numpy as np
        h = (self._export_size or self._fb_size())[1]
        projection = self.camera.projection_matrix()
        m = self._np_mvp(projection)
        # pixels per world unit at w = 1: the projection's own y scale
        sy = abs(projection.data()[5]) * h * 0.5
        w = ctr @ m[3, :3] + m[3, 3]
        if self.camera.perspective:
            w = w - rad                         # the sphere's nearest point
        with np.errstate(invalid="ignore", divide="ignore"):
            return 2.0 * rad * sy / np.where(w > 1e-9, w, np.nan)

    def _ensure_proto_draw(self, mesh, paint=None):
        """Static draw entry of one prototype: vcol/edges/texture VBOs from
        the LOCAL base chunk, three VAOs wiring them to the shared
        per-instance matrix buffer (divisor 1), built once per proto rev —
        and per container paint (issue #47)."""
        cache = getattr(self, "_proto_draw", None)
        if cache is None:
            cache = self._proto_draw = {}
        # While the placements (and so every prototype's bake) are as they
        # were, the entry is the one already made: re-deriving the base
        # chunk's fingerprint per prototype, per pass, per frame was a large
        # part of drawing 2 722 prototypes (live profile, #158).
        ckey = (id(mesh), _material_sig(paint))
        epoch = self._placements_epoch()
        fast = getattr(self, "_proto_draw_fast", None)
        if fast is None or fast[0] != epoch:
            fast = self._proto_draw_fast = (epoch, {})
        hit = fast[1].get(ckey)
        if hit is not None and cache.get(ckey) is hit:
            return hit
        entry = self._ensure_proto_draw_slow(mesh, paint, cache)
        fast[1][ckey] = entry
        return entry

    def _ensure_proto_draw_slow(self, mesh, paint, cache):
        base = self._proto_base_chunk(mesh, paint)
        key = (base["uid"], base.get("rev"))
        ckey = (id(mesh), _material_sig(paint))
        entry = cache.get(ckey)
        if entry is not None and entry["key"] == key:
            return entry
        if entry is not None:
            # The prototype changed: its GPU objects go back to the driver.
            # Replacing the entry alone kept 4 VAOs and 5 buffers alive per
            # edit of a component, for the whole session.
            self._destroy_proto_draw_entry(entry)

        def static_vbo(raw):
            vbo = QOpenGLBuffer(QOpenGLBuffer.VertexBuffer)
            vbo.setUsagePattern(QOpenGLBuffer.StaticDraw)
            vbo.create()
            vbo.bind()
            vbo.allocate(raw or b"\0" * 4, max(len(raw), 4))
            vbo.release()
            return vbo

        self._program.bind()
        vcol_raw = base["vcol"]
        edges_raw = base["edges"]
        dback_raw = base.get("dback", b"")
        # textures: pos(3)+uv(2), one run per (path, shade)
        tex_parts = []
        tex_runs = []
        start = 0
        for tkey, raw in base["by_texture"].items():
            tex_parts.append(raw)
            n = len(raw) // 20
            tex_runs.append((tkey, start, n))
            start += n
        entry = {"key": key,
                 "vcol_vbo": static_vbo(vcol_raw),
                 "vcol_count": len(vcol_raw) // 24,
                 "edges_vbo": static_vbo(edges_raw),
                 "edge_count": len(edges_raw) // 12,
                 "dback_vbo": static_vbo(dback_raw),
                 "dback_count": len(dback_raw) // 12,
                 "tex_vbo": static_vbo(b"".join(tex_parts)),
                 "tex_runs": tex_runs}
        entry.update(self._wire_proto_vaos(entry))
        # The main program stays BOUND. This is built mid-frame, from a pass
        # that is drawing with it, and releasing it here left every draw
        # call after this point without a shader: the first frame after a
        # prototype changed showed nothing from here on — the edited group,
        # its instanced neighbours, the axes, the figure. Inside a nested
        # group every edit changes a prototype, so every edit blanked the
        # group for a frame («por un segundo el grupo desaparece, pensé que
        # se había eliminado», Marco, 2026-09-11). With shadows on it never
        # showed: the shadow pass builds the entry first and rebinds its own
        # depth program afterwards.
        cache[ckey] = entry
        return entry

    def _wire_proto_vaos(self, statics) -> dict:
        """A per-instance matrix buffer and the four VAOs that draw the
        prototype's static buffers (``statics``: vcol/edges/dback/tex
        ``_vbo``) with it, divisor 1 — ``mat_sig`` empty. Program bound."""
        extra = self.context().extraFunctions()
        mat_vbo = QOpenGLBuffer(QOpenGLBuffer.VertexBuffer)
        mat_vbo.setUsagePattern(QOpenGLBuffer.DynamicDraw)
        mat_vbo.create()
        mat_vbo.bind()
        mat_vbo.allocate(64)
        mat_vbo.release()

        def wire_matrix():
            # Caller keeps the VAO bound; attach the matrix columns.
            mat_vbo.bind()
            for i, loc in enumerate(self._loc_inst):
                self._program.enableAttributeArray(loc)
                self._program.setAttributeBuffer(loc, GL_FLOAT, i * 16, 4, 64)
                extra.glVertexAttribDivisor(loc, 1)
            mat_vbo.release()

        def vao(vbo, attrs, stride):
            v = QOpenGLVertexArrayObject(self)
            v.create()
            v.bind()
            vbo.bind()
            for loc, offset, size in attrs:
                self._program.enableAttributeArray(loc)
                self._program.setAttributeBuffer(loc, GL_FLOAT, offset, size,
                                                 stride)
            vbo.release()
            wire_matrix()
            v.release()
            return v
        pos = (self._loc_pos, 0, 3)
        return {"mat_vbo": mat_vbo, "mat_sig": None,
                # vcol: pos(3)+rgb(3); edges, default-back tint: pos(3);
                # textures: pos(3)+uv(2)
                "vcol_vao": vao(statics["vcol_vbo"],
                                (pos, (self._loc_vcolor, 12, 3)), 24),
                "edges_vao": vao(statics["edges_vbo"], (pos,), 12),
                "dback_vao": vao(statics["dback_vbo"], (pos,), 12),
                "tex_vao": vao(statics["tex_vbo"],
                               (pos, (self._loc_uv, 12, 2)), 20)}

    def _proto_view(self, entry, mirrored: bool) -> dict:
        """The draw entry a batch of ``mirrored`` placements uses: the
        prototype's own, or its mirror view — the same static buffers with
        a matrix buffer and VAOs of its own, so a prototype placed both
        ways no longer refills one matrix buffer twice per pass, every
        frame (6 203 mirrored copies in #158)."""
        if not mirrored:
            return entry
        view = entry.get("mirror")
        if view is None:
            self._program.bind()
            view = dict(entry)
            view.pop("mirror", None)
            view.update(self._wire_proto_vaos(entry))
            view["mat_batch"] = None
            view["shared"] = True
            entry["mirror"] = view
        return view

    @staticmethod
    def _destroy_proto_draw_entry(entry) -> None:
        """Free one prototype draw entry's VAOs and buffers (GL context
        current) — and its mirror view's own (the static buffers are the
        entry's)."""
        mirror = entry.pop("mirror", None)
        if mirror is not None:
            for k in ("mat_vbo", "vcol_vao", "edges_vao", "dback_vao",
                      "tex_vao"):
                obj = mirror.get(k)
                try:
                    obj.destroy()
                    if k.endswith("_vao"):
                        obj.deleteLater()
                except (RuntimeError, AttributeError):
                    pass
        for k, obj in entry.items():
            if k.endswith("_vao") or k.endswith("_vbo"):
                try:
                    obj.destroy()
                    if k.endswith("_vao"):
                        obj.deleteLater()      # a QObject child of the viewport
                except RuntimeError:           # already gone with the context
                    pass

    def _update_inst_matrices(self, entry, groups) -> int:
        # The placements' matrices are in the epoch: with it and the ids,
        # nothing has to read sixteen numbers per placement per pass
        # (~20 ms a frame for 21 406 placements, issue #158). A groups
        # preview moves matrices under a frozen version; the epoch is
        # walked every tick then, so it still sees them.
        epoch_of = getattr(self, "_placements_epoch", None)
        if isinstance(groups, _InstanceBatch) and epoch_of is not None:
            # A frame's pool: its pool indices say which placements, and
            # the pool holds their immutable matrix rows already.
            previous = entry.get("mat_batch")
            if previous is groups:
                return len(groups)          # this very batch is in
            import numpy as np
            if (previous is not None and previous.mats is groups.mats
                    and np.array_equal(previous.idx, groups.idx)):
                entry["mat_batch"] = groups
                return len(groups)
            raw = groups.mats[groups.idx].tobytes()
            entry["mat_vbo"].bind()
            entry["mat_vbo"].allocate(raw, len(raw))
            entry["mat_vbo"].release()
            entry["mat_sig"] = None
            entry["mat_batch"] = groups
            return len(groups)
        if epoch_of is not None:
            sig = (epoch_of(), tuple(map(id, groups)))
        else:
            sig = tuple((id(g), tuple(g.xform.data())) for g in groups)
        if entry["mat_sig"] != sig:
            import numpy as np
            raw = np.asarray([list(g.xform.data()) for g in groups],
                             dtype=np.float32).tobytes()
            entry["mat_vbo"].bind()
            entry["mat_vbo"].allocate(raw, len(raw))
            entry["mat_vbo"].release()
            entry["mat_sig"] = sig
            entry["mat_batch"] = None
        return len(groups)

    def _instanced_batches(self, groups):
        """``[(placements, fade)]`` for one prototype, split by the edit
        context.

        The instanced path is a SEPARATE draw call, so the fade split the
        chunk buffers carry means nothing to it: while you were inside a
        group, every instanced placement kept drawing at full strength and
        the rest of the model did not dim at all («hago doble clic y lo demás
        no se atenúa», Marco, 2026-09-11 — his plaza had just become a
        container, which made its children instanced). Hiding works the same
        way: `hide` drops the surroundings instead of washing them.
        """
        sc = self.scene
        if sc.edit_group is None:
            return [(groups, 0.0)]
        mode = self._edit_rest_mode
        if mode not in ("hide", "fade"):
            return [(groups, 0.0)]
        # Keep the split flags while the batch and context stay. A batch
        # wholly on one side keeps its pool indices for matrix-buffer reuse.
        if isinstance(groups, _InstanceBatch):
            key = (self._placements_epoch(), id(sc.edit_group), sc.version)
            memo = getattr(groups, "split", None)
            if memo is None or memo[0] != key:
                flags = bytes(bool(self._draws_in_edit_context(g))
                              for g in groups)
                memo = groups.split = (key, flags,
                                       flags.translate(_FLIP_FLAGS),
                                       flags.count(1))
            outside = memo[3]
            if not outside:
                fuera, dentro = [], groups
            elif outside == len(groups):
                fuera, dentro = groups, []
            else:
                dentro = list(_compress(groups, memo[2]))
                fuera = list(_compress(groups, memo[1])) if mode == "fade" else []
        else:
            dentro = [g for g in groups if not self._draws_in_edit_context(g)]
            fuera = ([g for g in groups if self._draws_in_edit_context(g)]
                     if mode == "fade" else [])
        if mode == "hide":
            return [(dentro, 0.0)]
        fade = float(getattr(self, "_edit_rest_fade_strength",
                             EDIT_REST_FADE))
        return [(fuera, fade), (dentro, 0.0)]

    def _draw_instanced_faces_lean(self, by_proto, mode, extra) -> None:
        """The instanced faces pass of the shaded and textured styles: the
        very draws of the general loop below, in the same order, but each
        piece of GL state set only when it changes — on a plant of 2 000
        prototypes the per-batch uniform/cull/bind churn WAS the frame
        (#158). The calls are recorded; the next frame with the same
        batches (an orbit mostly keeps them) replays the list as is."""
        prog = self._program
        gl = self._gl
        # Hand the frame's work so far to the driver first. Fed thousands
        # of draws back to back, Mesa's Intel driver let an edge pixel
        # beside a face come out either way from one frame to the next
        # (1 pixel in ~7 frames on the plant of #158); the general loop's
        # pace hid it, and a flush here — which does not wait for the GPU —
        # makes every frame the same as that loop's.
        gl.glFlush()
        back_rgb = effective_back_color(
            self._view_style(), self.scene)
        key = (mode, tuple(back_rgb), id(getattr(self, "_tex_cache", None)),
               id(self._program), id(self.scene.edit_group),
               self.edit_rest_mode, self.edit_rest_fade)
        rec = getattr(self, "_lean_faces_rec", None)
        if (rec is not None and rec[0] == key and rec[1] is by_proto
                and all(e.get("mat_batch") is b for e, b in rec[2])):
            rec[3].replay(self._gl_replay())
            return
        tape = _GlTape()
        pairs: list = []
        back_vec = QVector4D(back_rgb[0], back_rgb[1], back_rgb[2], 1.0)
        # What the general loop never relies on is unknown on entry (None:
        # the first use sets it); the cull and textures switches are off
        # between passes, as that loop assumes too.
        state = {"fade": None, "vcol": None, "back": False, "cull": False,
                 "front": None, "tex": 0, "shade": None, "cut": None}

        def need(key_, value, apply):
            if state[key_] != value:
                apply(value)
                state[key_] = value

        def set_vcol(v):
            tape.uniform_i(prog, self._loc_use_vcolor, v)

        def set_cull(on):
            if on:
                tape.gl(gl.glEnable, tape.ENABLE, GL_CULL_FACE)
                tape.gl(gl.glCullFace, tape.CULL, GL_FRONT)
            else:
                tape.gl(gl.glDisable, tape.DISABLE, GL_CULL_FACE)

        def set_shade(v):
            tape.uniform_f(prog, self._loc_shade, float(v))

        def set_tex(v):
            tape.uniform_i(prog, self._loc_use_tex, v)

        def set_cut(v):
            tape.uniform_i(prog, self._loc_hard_cutout, v)
            # The foliage mark for the ambient occlusion (see _set_cutout).
            tape.stencil_func(gl.glStencilFunc, GL_ALWAYS,
                              AO_FOLIAGE_BIT if v else 0, 0xFF)

        def set_front(mirrored):
            tape.gl(gl.glFrontFace, tape.FRONT, GL_CW if mirrored else GL_CCW)

        def set_fade(v):
            tape.uniform_f(prog, self._loc_fade, v)

        def set_color(r, g, b):
            # _set_color: the colour, and the back kept in step.
            v = QVector4D(r, g, b, 1.0)
            tape.uniform_4f(prog, self._loc_color, v)
            tape.uniform_4f(prog, self._loc_back_color, v)
        bound = None
        back_tint = not _NO_BACK_TINT
        cacheable = True
        draw = extra.glDrawArraysInstanced
        for mesh, paint, groups, mirrored in by_proto.values():
            entry = self._proto_view(self._ensure_proto_draw(mesh, paint),
                                     mirrored)
            need("front", mirrored, set_front)
            for lote, fade in self._instanced_batches(groups):
                if not lote:
                    continue
                n = self._update_inst_matrices(entry, lote)
                if entry.get("mat_batch") is lote:
                    pairs.append((entry, lote))
                else:
                    cacheable = False          # an edit-context split
                need("fade", fade, set_fade)
                if entry["vcol_count"]:
                    need("cull", False, set_cull)
                    need("vcol", 1, set_vcol)
                    if not state["back"]:
                        tape.uniform_4f(prog, self._loc_back_color, back_vec)
                        state["back"] = True
                    bound = entry["vcol_vao"]
                    tape.bind_vao(bound)
                    tape.draw(draw, GL_TRIANGLES, 0, entry["vcol_count"], n)
                if entry["tex_runs"]:
                    need("cull", False, set_cull)
                    need("vcol", 0, set_vcol)
                    bound = entry["tex_vao"]
                    tape.bind_vao(bound)
                    if mode == "shaded":
                        for (path, shade), s0, cnt in entry["tex_runs"]:
                            r, g, b = self._texture_avg_color(path)
                            need("shade", float(shade), set_shade)
                            set_color(r, g, b)
                            state["back"] = False
                            tape.draw(draw, GL_TRIANGLES, s0, cnt, n)
                    else:
                        need("tex", 1, set_tex)
                        for (path, shade), s0, cnt in entry["tex_runs"]:
                            tex = self._get_texture(path)
                            if tex is None:
                                continue
                            need("shade", float(shade), set_shade)
                            need("cut", 1 if getattr(tex, "_cutout", False)
                                 else 0, set_cut)
                            tape.tex_bind(tex, 0)
                            tape.draw(draw, GL_TRIANGLES, s0, cnt, n)
                            tape.tex_release(tex, 0)
                        need("cut", 0, set_cut)
                        need("tex", 0, set_tex)
                    need("shade", 1.0, set_shade)
                if entry.get("dback_count") and back_tint:
                    need("cull", True, set_cull)
                    need("vcol", 0, set_vcol)
                    bound = entry["dback_vao"]
                    tape.bind_vao(bound)
                    tape.draw(draw, GL_TRIANGLES, 0, entry["dback_count"], n)
        if bound is not None:
            tape.release_vao(bound)
        need("cull", False, set_cull)
        if state["vcol"] is not None:
            need("vcol", 0, set_vcol)
        if state["shade"] is not None:
            need("shade", 1.0, set_shade)
        if state["front"] is not None:
            need("front", False, set_front)
        self._lean_faces_rec = ((key, by_proto, pairs, tape) if cacheable
                                else None)

    def _draw_face_material_runs(self, mode, style, sorted_triangles=False) -> None:
        """Draw translucent material buffers sorted, opaque, or in flat styles."""
        from core.transparency import transparency_draws
        if mode == "wireframe" or not self._face_transparency_runs:
            return
        flat = mode in ("hidden_line", "monochrome")
        opaque = not style.material_transparency or flat
        xray = xray_enabled(style) and mode != "wireframe"
        eye, forward = self.camera.eye().toTuple(), self.camera.forward().toTuple()
        key = (eye, forward, sorted_triangles)
        if key != self._transparency_order_key:
            self._transparency_order_key = key
            self._transparency_order = transparency_draws(
                self._face_transparency_runs, eye, forward, sorted_triangles)
        self._gl.glDepthMask(GL_TRUE if opaque and not xray else GL_FALSE)
        self._gl.glEnable(GL_POLYGON_OFFSET_FILL)
        self._gl.glPolygonOffset(1.0, 1.0)
        try:
            for run, first, count in self._transparency_order:
                alpha = 1.0 if opaque else run.opacity
                textured = run.path is not None and mode in ("textures", "xray")
                tex = self._get_texture(run.path) if textured else None
                if textured and tex is None:
                    continue
                self._program.setUniformValue1f(self._loc_opacity, alpha)
                self._program.setUniformValue(self._loc_use_tex, int(textured))
                self._program.setUniformValue(self._loc_use_vcolor, int(run.path is None and not flat))
                self._program.setUniformValue1f(self._loc_shade, run.shade)
                if flat or (run.path is not None and not textured):
                    rgb = (style.front_color if flat else
                           tuple(c * run.shade for c in self._texture_avg_color(run.path)))
                    self._set_color(*rgb, alpha)
                    if mode == "monochrome":
                        self._set_back_face_color()
                    else:
                        self._program.setUniformValue(self._loc_back_color, QVector4D(*rgb, alpha))
                if flat or run.side == "both":
                    self._gl.glDisable(GL_CULL_FACE)
                else:
                    self._gl.glEnable(GL_CULL_FACE)
                    self._gl.glCullFace(GL_BACK if run.side == "front" else GL_FRONT)
                vao = self._tex_faces_vao if run.path is not None else self._faces_vao
                vao.bind()
                if tex is not None:
                    tex.bind(0)
                self._gl.glDrawArrays(GL_TRIANGLES, first, count)
                if tex is not None:
                    tex.release(0)
                vao.release()
        finally:
            self._gl.glDisable(GL_CULL_FACE)
            self._gl.glDisable(GL_POLYGON_OFFSET_FILL)
            self._gl.glDepthMask(GL_FALSE if xray else GL_TRUE)
            self._program.setUniformValue(self._loc_use_tex, 0)
            self._program.setUniformValue(self._loc_use_vcolor, 0)
            self._program.setUniformValue1f(self._loc_opacity, 1.0)
            self._program.setUniformValue1f(self._loc_shade, 1.0)
            self._set_back_face_color()

    def _draw_instanced_faces(self, mode, style) -> None:
        by_proto = self._gather_instanced()
        if not by_proto or mode == "wireframe":
            return
        extra = self.context().extraFunctions()
        self._gl.glEnable(GL_POLYGON_OFFSET_FILL)
        self._gl.glPolygonOffset(1.0, 1.0)
        xray = xray_enabled(style)
        if xray:
            self._gl.glDepthMask(GL_FALSE)
        # The prototype's tones were baked for ITS orientation (#482).
        self._program.setUniformValue(self._loc_reshade, 1)
        if mode in ("shaded", "textures") and _lean_instanced() and not xray:
            self._draw_instanced_faces_lean(by_proto, mode, extra)
            by_proto = {}
        for mesh, paint, groups, mirrored in by_proto.values():
            entry = self._proto_view(self._ensure_proto_draw(mesh, paint),
                                     mirrored)
            self._front_face(mirrored)
            for lote, fade in self._instanced_batches(groups):
                if not lote:
                    continue
                n = self._update_inst_matrices(entry, lote)
                self._program.setUniformValue1f(self._loc_fade, fade)
                if entry["vcol_count"]:
                    if mode in ("hidden_line", "monochrome"):
                        self._program.setUniformValue(self._loc_use_vcolor, 0)
                        fr = style.front_color
                        self._set_color(fr[0], fr[1], fr[2], 1.0)
                        if mode == "hidden_line":
                            self._program.setUniformValue(
                                self._loc_back_color,
                                QVector4D(fr[0], fr[1], fr[2], 1.0))
                        else:
                            self._set_back_face_color()
                    else:
                        self._program.setUniformValue(self._loc_use_vcolor, 1)
                        self._set_back_face_color()
                    entry["vcol_vao"].bind()
                    extra.glDrawArraysInstanced(
                        GL_TRIANGLES, 0, entry["vcol_count"], n)
                    entry["vcol_vao"].release()
                    self._program.setUniformValue(self._loc_use_vcolor, 0)
                if entry["tex_runs"]:
                    if mode in ("hidden_line", "monochrome"):
                        fr = style.front_color
                        self._set_color(fr[0], fr[1], fr[2], 1.0)
                        entry["tex_vao"].bind()
                        for _tk, s0, cnt in entry["tex_runs"]:
                            extra.glDrawArraysInstanced(GL_TRIANGLES, s0, cnt, n)
                        entry["tex_vao"].release()
                    elif mode == "shaded":
                        entry["tex_vao"].bind()
                        for (path, shade), s0, cnt in entry["tex_runs"]:
                            r, g, b = self._texture_avg_color(path)
                            self._program.setUniformValue1f(
                                self._loc_shade, float(shade))
                            self._set_color(r, g, b, 1.0)
                            extra.glDrawArraysInstanced(GL_TRIANGLES, s0, cnt, n)
                        entry["tex_vao"].release()
                        self._program.setUniformValue1f(self._loc_shade, 1.0)
                    else:            # textures / xray
                        self._program.setUniformValue(self._loc_use_tex, 1)
                        entry["tex_vao"].bind()
                        for (path, shade), s0, cnt in entry["tex_runs"]:
                            tex = self._get_texture(path)
                            if tex is None:
                                continue
                            self._program.setUniformValue1f(
                                self._loc_shade, float(shade))
                            self._set_cutout(getattr(tex, "_cutout", False))
                            tex.bind(0)
                            extra.glDrawArraysInstanced(GL_TRIANGLES, s0, cnt, n)
                            tex.release(0)
                        entry["tex_vao"].release()
                        self._set_cutout(False)
                        self._program.setUniformValue1f(self._loc_shade, 1.0)
                        self._program.setUniformValue(self._loc_use_tex, 0)
                if (entry.get("dback_count") and not _NO_BACK_TINT
                        and mode in ("textures", "shaded") and not xray):
                    # The default back, as the consolidated pass draws it.
                    self._gl.glEnable(GL_CULL_FACE)
                    self._gl.glCullFace(GL_FRONT)
                    self._program.setUniformValue(self._loc_use_vcolor, 0)
                    entry["dback_vao"].bind()
                    extra.glDrawArraysInstanced(
                        GL_TRIANGLES, 0, entry["dback_count"], n)
                    entry["dback_vao"].release()
                    self._gl.glDisable(GL_CULL_FACE)
        self._front_face(False)
        self._program.setUniformValue(self._loc_reshade, 0)
        self._program.setUniformValue1f(self._loc_fade, 0.0)
        if xray:
            self._program.setUniformValue1f(self._loc_opacity, 1.0)
            self._gl.glDepthMask(GL_FALSE)
        self._gl.glDisable(GL_POLYGON_OFFSET_FILL)

    def _draw_instanced_raw(self) -> None:
        """Geometry-only instanced draw — the section-fill stencil pass."""
        by_proto = getattr(self, "_frame_instanced", None)
        if not by_proto:
            return
        extra = self.context().extraFunctions()
        for mesh, paint, groups, mirrored in by_proto.values():
            entry = self._proto_view(self._ensure_proto_draw(mesh, paint),
                                     mirrored)
            n = self._update_inst_matrices(entry, groups)
            if entry["vcol_count"]:
                entry["vcol_vao"].bind()
                extra.glDrawArraysInstanced(
                    GL_TRIANGLES, 0, entry["vcol_count"], n)
                entry["vcol_vao"].release()
            if entry["tex_runs"]:
                entry["tex_vao"].bind()
                for _tk, s0, cnt in entry["tex_runs"]:
                    extra.glDrawArraysInstanced(GL_TRIANGLES, s0, cnt, n)
                entry["tex_vao"].release()

    def _draw_back_edges(self, color, w: int, h: int) -> None:
        """Back Edges (K, issue #234): the edges a face hides, dashed, over
        the opaque model — where a bar or a frame member continues behind
        a face in a shop drawing. The faces already wrote their depth
        (pushed back by the polygon offset, so an edge lying ON a face is
        not «behind» it): what fails that test is drawn with GL_GREATER and
        a dash measured along each line, without writing depth."""
        dpr = max(1.0, float(self.devicePixelRatioF()))
        self._program.setUniformValue(self._loc_viewport_px,
                                      QVector2D(float(w), float(h)))
        self._program.setUniformValue1f(self._loc_dash_px, 4.0 * dpr)
        self._program.setUniformValue(self._loc_stipple, 4)
        self._gl.glDepthFunc(GL_GREATER)
        self._gl.glDepthMask(GL_FALSE)
        self._set_color(*color, 1.0)
        if self._edges_count > 0:
            self._edges_vao.bind()
            for _vs, _vc in getattr(self, "_frame_edge_spans",
                                    ((0, self._edges_count),)):
                self._gl.glDrawArrays(GL_LINES, _vs, _vc)
            self._edges_vao.release()
        self._draw_instanced_edges()
        self._gl.glDepthFunc(GL_LEQUAL)
        self._gl.glDepthMask(GL_TRUE)
        self._program.setUniformValue(self._loc_stipple, 0)

    def _xray_face_depth(self) -> None:
        """Write every face's depth and no colour — X-ray's translucent
        face pass leaves the depth buffer without them. Same polygon offset
        as the faces, so an edge lying ON a face still counts as in front."""
        self._gl.glColorMask(False, False, False, False)
        self._gl.glEnable(GL_POLYGON_OFFSET_FILL)
        self._gl.glPolygonOffset(1.0, 1.0)
        if self._faces_count > 0:
            self._faces_vao.bind()
            self._gl.glDrawArrays(GL_TRIANGLES, 0, self._faces_count)
            self._faces_vao.release()
        if self._tex_faces_count > 0:
            self._tex_faces_vao.bind()
            self._gl.glDrawArrays(GL_TRIANGLES, 0, self._tex_faces_count)
            self._tex_faces_vao.release()
        self._draw_instanced_raw()
        self._gl.glDisable(GL_POLYGON_OFFSET_FILL)
        self._gl.glColorMask(True, True, True, True)

    def _draw_instanced_edges_lean(self, by_proto, extra) -> None:
        """:meth:`_draw_instanced_edges`'s draws, the fade set only when it
        changes, recorded and replayed while the batches stay (see
        :meth:`_draw_instanced_faces_lean`)."""
        prog = self._program
        key = (id(self._program), id(self.scene.edit_group),
               self.edit_rest_mode, self.edit_rest_fade)
        rec = getattr(self, "_lean_edges_rec", None)
        if (rec is not None and rec[0] == key and rec[1] is by_proto
                and all(e.get("mat_batch") is b for e, b in rec[2])):
            rec[3].replay(self._gl_replay())
            return
        tape = _GlTape()
        pairs: list = []
        cacheable = True
        fade_now = None
        bound = None
        draw = extra.glDrawArraysInstanced
        for mesh, paint, groups, mirrored in by_proto.values():
            entry = self._proto_view(self._ensure_proto_draw(mesh, paint),
                                     mirrored)
            if not entry["edge_count"]:
                continue
            for lote, fade in self._instanced_batches(groups):
                if not lote:
                    continue
                n = self._update_inst_matrices(entry, lote)
                if entry.get("mat_batch") is lote:
                    pairs.append((entry, lote))
                else:
                    cacheable = False
                if fade != fade_now:
                    tape.uniform_f(prog, self._loc_fade, fade)
                    fade_now = fade
                bound = entry["edges_vao"]
                tape.bind_vao(bound)
                tape.draw(draw, GL_LINES, 0, entry["edge_count"], n)
        if bound is not None:
            tape.release_vao(bound)
        tape.uniform_f(prog, self._loc_fade, 0.0)
        self._lean_edges_rec = ((key, by_proto, pairs, tape) if cacheable
                                else None)

    def _gl_replay(self):
        """core._native's GlReplay for this viewport's GL context (the
        experimental engine), or ``None``: tapes then replay through the
        PySide wrappers."""
        if not _LEAN_NATIVE_REPLAY:
            return None
        ctx = self.context()
        memo = getattr(self, "_gl_replay_memo", None)
        if memo is not None and memo[0] is ctx:
            return memo[1]
        replay = None
        from core import _native
        mod = _native.native
        if mod is not None and hasattr(mod, "GlReplay") and ctx is not None:
            try:
                addrs = [int(ctx.getProcAddress(n) or 0) for n in _TAPE_FUNCS]
                if all(_callable_proc(a) for a in addrs):
                    replay = mod.GlReplay(addrs)
            except Exception:  # noqa: BLE001 — a missing entry: Python
                replay = None
        self._gl_replay_memo = (ctx, replay)
        return replay

    def _draw_instanced_edges(self) -> None:
        by_proto = getattr(self, "_frame_instanced", None)
        if not by_proto:
            return
        extra = self.context().extraFunctions()
        if _lean_instanced():
            self._draw_instanced_edges_lean(by_proto, extra)
            return
        for mesh, paint, groups, mirrored in by_proto.values():
            entry = self._proto_view(self._ensure_proto_draw(mesh, paint),
                                     mirrored)
            if not entry["edge_count"]:
                continue
            for lote, fade in self._instanced_batches(groups):
                if not lote:
                    continue
                n = self._update_inst_matrices(entry, lote)
                self._program.setUniformValue1f(self._loc_fade, fade)
                entry["edges_vao"].bind()
                extra.glDrawArraysInstanced(GL_LINES, 0,
                                            entry["edge_count"], n)
                entry["edges_vao"].release()
        self._program.setUniformValue1f(self._loc_fade, 0.0)
