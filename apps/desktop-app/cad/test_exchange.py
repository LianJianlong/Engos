import tempfile
import unittest
from pathlib import Path
import exchange as e


class Exchange(unittest.TestCase):
    def test_roundtrip(self):
        item=dict(name="墙 A",origin=[10,20,30],size=[1000,200,3000],openings=[[250,0,500,2000]],pbs="P1",cbs="C2")
        with tempfile.TemporaryDirectory() as d:
            for ext in ["step","ifc","dxf"]:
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
                else:
                    self.assertAlmostEqual(row["z"],30)
                    self.assertEqual(row["ring"][0],[10,20])

    def test_holes(self):
        rings=[[(0,0),(100,0),(100,100),(0,100)],[(10,10),(20,10),(20,20),(10,20)]]
        item=dict(name="plate",origin=[0,0,0],size=[100,100,100],layers=[[0,100,[rings]]])
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"plate.dxf"
            e.run("write_dxf",path,[item])
            rows=e.run("read_dxf",path,[])
            self.assertEqual(len(rows),1)
            self.assertEqual(len(rows[0]["holes"]),1)

    def test_profile(self):
        shape=e.prism([[(0,0),(100,0),(100,100),(0,100),(0,0)],[(10,10),(20,10),(20,20),(10,20)]],(0,0,0),100)
        self.assertAlmostEqual(e.triangulate(shape)["volume"],0.00099)


if __name__=="__main__":
    unittest.main()
