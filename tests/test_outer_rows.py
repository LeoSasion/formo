# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only outer-ring packing for deletion and plane checks."""
import numpy as np
import pytest
from PySide6.QtGui import QVector3D as V

from core.history import _packed_outer_loops
from core.mesh import Face, Mesh, Vertex, packed_outer_rows


def _grid():
    m = Mesh()
    for i in range(144):
        x, y = i % 12, i // 12
        m.add_face([V(x, y, -0.), V(x+1, y, -0.),
                    V(x+1, y+1, -0.), V(x, y+1, -0.)])
    return m


def test_repeated_positions_rebuilt_after_mutation_and_detachment():
    m = _grid()
    corner = m.faces[37].loop[2]
    m.faces[-1].loop[1] = Vertex(V(1.5, -7., 10.))
    before, offsets = _packed_outer_loops(m.faces)
    assert before.shape == (4*144, 3)
    assert before.dtype == np.float32
    assert offsets == list(range(0, 4*145, 4))
    corner.position.setZ(43.125)
    after, fresh_offsets = packed_outer_rows(m.faces)
    flat = [v for f in m.faces for v in f.loop]
    expected = np.asarray([v.position.toTuple() for v in flat], dtype=np.float32)
    assert fresh_offsets == offsets
    assert after.tobytes() == expected.tobytes()
    assert not (before[:, 2] == 43.125).any()
    assert np.count_nonzero(after[:, 2] == 43.125) == flat.count(corner) == 4


@pytest.mark.parametrize("kind", ["face", "vertex", "vector", "empty", "loop"])
def test_special_sources_keep_ordered_access(kind):
    class Other(Face):
        pass

    class Point(Vertex):
        pass

    class Record(V):
        reads = 0

        def toTuple(self):
            self.reads += 1
            return [self.x(), self.y(), float(self.reads)]

    m = _grid()
    f = m.faces[38]
    v = f.loop[2]
    if kind == "face":
        m.faces[38] = Other(f.loop)
    elif kind == "vertex":
        f.loop[2] = Point(v.position)
    elif kind == "vector":
        v.position = Record(v.position)
    elif kind == "empty":
        f.loop = []
    elif kind == "loop":
        f.loop = tuple(f.loop)
    assert packed_outer_rows(m.faces) is None
    flat, offsets = _packed_outer_loops(m.faces)
    assert len(flat) == offsets[-1] == sum(len(f.loop) for f in m.faces)
    if kind == "vector":
        assert v.position.reads == 4
        assert flat[flat[:, 2] > 0, 2].tolist() == [1., 2., 3., 4.]

def test_per_instance_conversion_can_return_a_sequence_of_heights():
    m = _grid()
    p = m.faces[38].loop[2].position
    values = iter([1., 2., 3., 4.])

    def height():
        return p.x(), p.y(), next(values)

    p.toTuple = height
    assert packed_outer_rows(m.faces) is None
    flat, _ = _packed_outer_loops(m.faces)
    assert flat[flat[:, 2] > 0, 2].tolist() == [1., 2., 3., 4.]

def test_an_instance_override_sees_every_visit():
    m = _grid()
    v = m.faces[17].loop[0]
    seen = []

    def move():
        seen.append(None)
        return (float(len(seen)), 2., 3.)

    v.position.toTuple = move
    assert packed_outer_rows(m.faces) is None
    assert not seen
    coords, _ = _packed_outer_loops(m.faces)
    indices = [i for i, w in enumerate(x for face in m.faces for x in face.loop) if w is v]
    assert len(seen) == len(indices) == 4
    assert coords[indices, 0].tolist() == [1., 2., 3., 4.]
