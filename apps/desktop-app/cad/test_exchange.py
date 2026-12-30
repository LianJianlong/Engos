import tempfile
import unittest
from pathlib import Path
import exchange as e


class Exchange(unittest.TestCase):
    def test_roundtrip(self):
        item=dict(name="墙 A",origin=[10,20,30],size=[1000,200,3000],openings=[[250,0,500,2000]],pbs="P1",cbs="C2")
        with tempfile.TemporaryDirectory() as d:
            for ext in ["step","ifc"]:
                p=Path(d)/("test."+ext)
                e.run("write_"+ext,p,[item])
                data=e.run("read_"+ext,p,[])
                self.assertEqual(len(data),1)
                row=data[0]
                if ext=="step":
                    self.assertAlmostEqual(row["volume"],0.4)
                elif ext=="ifc":
                    self.assertEqual(row["name"],item["name"])
                    self.assertEqual(row["pbs"],"P1")
                    self.assertAlmostEqual(max(v[2] for v in row["points"]),3030)
    def test_dxf_holes(self):
        import ezdxf
        doc=ezdxf.new("R2010");doc.units=ezdxf.units.MM;space=doc.modelspace()
        rings=[[(0,0),(100,0),(100,100),(0,100)],[(10,10),(20,10),(20,20),(10,20)]]
        for tag,ring in zip(["OUTER","HOLE"],rings):
            name="ENGOS_EXTERNAL_"+tag;doc.layers.add(name);space.add_lwpolyline(ring,close=True,dxfattribs={"elevation":30,"layer":name})
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"plate.dxf";doc.saveas(path);rows=e.run("read_dxf",path,[])
            self.assertEqual(len(rows),1);self.assertEqual(len(rows[0]["holes"]),1);self.assertAlmostEqual(rows[0]["z"],30)
            with self.assertRaisesRegex(ValueError,"Legacy DXF envelope export disabled"):
                e.run("write_dxf",Path(d)/"blocked.dxf",[{"name":"old"}])
            self.assertFalse((Path(d)/"blocked.dxf").exists())

    def test_profile(self):
        shape=e.prism([[(0,0),(100,0),(100,100),(0,100),(0,0)],[(10,10),(20,10),(20,20),(10,20)]],(0,0,0),100)
        self.assertAlmostEqual(e.triangulate(shape)["volume"],0.00099)


if __name__=="__main__":
    unittest.main()
