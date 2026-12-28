// Ghidra headless script. Before analysis (argument "seed"): add RAM and peripheral areas and
// start at the vector table. After analysis (argument: output folder): write C, assembly and a
// function list.
//@category Shokado
import java.io.*;
import ghidra.app.decompiler.*;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.SourceType;

public class Export extends GhidraScript {
    public void run() throws Exception {
        String arg = getScriptArgs()[0];
        if (arg.equals("seed")) seed(); else export(new File(arg));
    }

    void seed() throws Exception {
        Address base = currentProgram.getMinAddress(); // before RAM is added below it
        long[][] areas = {{0x20000000L, 0x20000}, {0x24000000L, 0x80000}, {0x30000000L, 0x48000},
                          {0x38000000L, 0x10000}, {0x40000000L, 0x20000000}, {0xE0000000L, 0x100000}};
        for (long[] a : areas)
            currentProgram.getMemory().createUninitializedBlock(
                "m" + Long.toHexString(a[0]), toAddr(a[0]), a[1], false);
        // 16 core vectors and up to 150 interrupts
        for (int i = 1; i < 166; i++) {
            long v = getInt(base.add(4 * i)) & 0xffffffffL;
            Address target = toAddr(v & ~1L);
            if ((v & 1) == 0 || !currentProgram.getMemory().getLoadedAndInitializedAddressSet().contains(target))
                continue;
            if (currentProgram.getListing().getInstructionContaining(target) == null)
                currentProgram.getProgramContext().setValue(currentProgram.getRegister("TMode"),
                target, target, java.math.BigInteger.ONE);
            disassemble(target);
            if (getFunctionAt(target) == null) createFunction(target, null);
        }
    }

    void export(File out) throws Exception {
        out.mkdirs();
        String name = currentProgram.getName().replace(".bin", "");
        File c = new File(out, "decompiled"), d = new File(out, "disasm");
        c.mkdirs();
        d.mkdirs();
        for (Function f : currentProgram.getFunctionManager().getFunctions(true))
            if (f.getName().startsWith("FUN_"))
                f.setName("func_" + f.getName().substring(4), SourceType.ANALYSIS);
        DecompInterface decompiler = new DecompInterface();
        decompiler.openProgram(currentProgram);
        int count = 0, failed = 0;
        try (PrintWriter code = new PrintWriter(new File(c, name + ".c"));
             PrintWriter list = new PrintWriter(new File(d, name + "_functions.csv"))) {
            list.println("address,name,size,callers");
            for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
                list.println(f.getEntryPoint() + "," + f.getName() + "," + f.getBody().getNumAddresses()
                    + "," + f.getCallingFunctions(monitor).size());
                DecompileResults r = decompiler.decompileFunction(f, 60, monitor);
                code.println("// " + f.getEntryPoint());
                if (r.decompileCompleted()) code.println(r.getDecompiledFunction().getC());
                else { code.println("// failed: " + r.getErrorMessage()); failed++; }
                count++;
            }
        }
        try (PrintWriter asm = new PrintWriter(new File(d, name + ".s"))) {
            for (Instruction i : currentProgram.getListing().getInstructions(true)) {
                Function f = getFunctionAt(i.getAddress());
                if (f != null) asm.println("\n" + f.getName() + ":");
                asm.println(i.getAddress() + "  " + i);
            }
        }
        println(name + ": " + count + " functions, " + failed + " not decompiled");
    }
}
