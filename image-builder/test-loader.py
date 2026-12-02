#!/usr/bin/python3
import contextlib, importlib.machinery, importlib.util, io, tempfile, unittest
from pathlib import Path
from unittest.mock import patch
BASE=Path(__file__).resolve().parent
loader=importlib.machinery.SourceFileLoader("fpga_load",str(BASE/"fpga-load"))
spec=importlib.util.spec_from_loader(loader.name,loader)
m=importlib.util.module_from_spec(spec)
loader.exec_module(m)

class LoaderTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.work=Path(self.tmp.name)
        self.base=BASE/"build/rootfs/boot/firmware/socfpga_cyclone5_de10_nano.dtb"
        self.rbf=self.work/"test.rbf"
        self.rbf.write_bytes(b"test-only-not-a-hardware-bitstream")
        self.out=self.work/"prepared.dtbo"
    def compile(self,text):
        source=self.work/"provided.dts"
        source.write_text(text)
        result=self.work/"provided.dtbo"
        m.command("dtc","-@","-I","dts","-O","dtb","-o",result,source)
        return result
    def test_generated_overlay_resolves_and_contains_three_bridges(self):
        m.prepare_overlay(self.base,None,"fpga-load/test.rbf",self.out)
        self.assertEqual(m.getprop(self.out,"/fragment@0/__overlay__","firmware-name"),"fpga-load/test.rbf")
        self.assertEqual(len(m.getprop(self.out,"/fragment@0/__overlay__","fpga-bridges","x").split()),3)
    def test_optional_peripheral_overlay_resolves(self):
        supplied=self.compile('''/dts-v1/; /plugin/; / { fragment@0 {
            target-path="/soc/base_fpga_region"; __overlay__ {
            test-device { compatible="test,unbound-device"; }; }; }; };''')
        m.prepare_overlay(self.base,supplied,"fpga-load/test.rbf",self.out)
        self.assertEqual(m.getprop(self.out.with_suffix(".merged.dtb"),
            "/soc/base_fpga_region/test-device","compatible"),"test,unbound-device")
    def test_wrong_overlay_target_rejected(self):
        supplied=self.compile('''/dts-v1/; /plugin/; / { fragment@0 {
            target-path="/soc"; __overlay__ { }; }; };''')
        with self.assertRaises(m.LoadError):
            m.prepare_overlay(self.base,supplied,"fpga-load/test.rbf",self.out)
    def test_partial_overlay_rejected(self):
        supplied=self.compile('''/dts-v1/; /plugin/; / { fragment@0 {
            target-path="/soc/base_fpga_region"; __overlay__ { partial-fpga-config; }; }; };''')
        with self.assertRaises(m.LoadError):
            m.prepare_overlay(self.base,supplied,"fpga-load/test.rbf",self.out)
    def test_unresolved_symbol_rejected(self):
        supplied=self.compile('''/dts-v1/; /plugin/; / { fragment@0 {
            target-path="/soc/base_fpga_region"; __overlay__ {
            test-device { interrupt-parent=<&missing_controller>; }; }; }; };''')
        with self.assertRaises(m.LoadError):
            m.prepare_overlay(self.base,supplied,"fpga-load/test.rbf",self.out)
    def test_empty_and_wrong_extension_rejected(self):
        self.rbf.write_bytes(b"")
        with self.assertRaises(m.LoadError): m.read_rbf(self.rbf)
        wrong=self.work/"test.sof"; wrong.write_bytes(b"data")
        with self.assertRaises(m.LoadError): m.read_rbf(wrong)
    def test_dryrun_has_no_backend_side_effect(self):
        with patch.object(m,"ensure_backend") as backend, patch.object(m,"deactivate") as remove:
            with contextlib.redirect_stdout(io.StringIO()):
                m.main(["--dry-run","--base-dtb",str(self.base),str(self.rbf)])
            backend.assert_not_called(); remove.assert_not_called()
    def test_missing_rbf_leaves_previous_design_alone(self):
        with patch.object(m,"deactivate") as remove:
            with self.assertRaises(OSError): m.main([str(self.work/"absent.rbf")])
            remove.assert_not_called()
    def test_foreign_overlay_blocks_management(self):
        overlays=self.work/"overlays"; overlays.mkdir(); (overlays/"foreign").mkdir()
        with patch.object(m,"OVERLAYS",overlays):
            with self.assertRaises(m.LoadError): m.require_exclusive()
    def test_failed_kernel_activation_is_reported_and_cleaned(self):
        def prepare(base,supplied,name,destination,*,zynq=False): destination.write_bytes(b"overlay")
        with patch.object(m,"RUN",self.work/"run"), patch.object(m,"FIRMWARE",self.work/"firmware"), \
             patch.object(m,"command"), patch.object(m,"prepare_overlay",side_effect=prepare), \
             patch.object(m,"ensure_backend"), patch.object(m,"require_exclusive"), \
             patch.object(m,"deactivate") as remove, \
             patch.object(m,"activate",side_effect=OSError("kernel rejected image")):
            with self.assertRaisesRegex(m.LoadError,"Programming failed"):
                m.main([str(self.rbf)])
            self.assertEqual(remove.call_count,2)
            self.assertFalse((self.work/"run/active.json").exists())
    def test_binary_attribute_readback_mismatch_blocks_activation(self):
        with patch.object(m,"ITEM") as item:
            (item/"dtbo").read_bytes.return_value=b"truncated"
            with self.assertRaisesRegex(m.LoadError,"complete overlay"):
                m.activate(b"complete-overlay-blob")
            (item/"status").write_text.assert_not_called()
    def test_failed_removal_preserves_item(self):
        with patch.object(m,"ITEM") as item:
            item.exists.return_value=True
            (item/"status").write_text.side_effect=OSError("busy")
            with self.assertRaises(OSError): m.deactivate()
            item.rmdir.assert_not_called()

if __name__=="__main__":
    unittest.main(verbosity=2)
