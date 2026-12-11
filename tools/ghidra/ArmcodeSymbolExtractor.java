// Ghidra 12+ headless post-script for DMC-GM1 03_armcode.decoded.bin (ARMv7-A)
// Resolves C-string starts, direct xrefs, and 32-bit literal-pool pointers to decompile
// candidate YUV/JPEG/Cache/Input routines to C.
//@category GM1

import java.io.File;
import java.io.FileWriter;
import java.io.PrintWriter;
import java.util.*;

import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.symbol.Reference;
import ghidra.program.model.symbol.ReferenceIterator;

public class ArmcodeSymbolExtractor extends GhidraScript {

    private static final String[] TARGET_STRINGS = new String[] {
        "Segment_YCIn_AdrConv",
        "ulSrcAdrY",
        "ulSrcAdrC",
        "Arrange JPEG memory OK!",
        "arm - init sdcard",
        "arm - make yc",
        "arm - update cache",
        "netmw_wlv_dlna_file_open",
        "netmw_wlv_dlna_file_data",
        "startup screen %d",
        "netmw_clear_wlv_disp_mode",
        "recv msg=0x%x",
        "TOUCH RELEASE",
        "TOUCH FLICK",
        "RIGHT KEY PRESSED",
        "LEFT KEY PRESSED",
        "KEY RELEASED"
    };

    private static String escapeJson(String s) {
        if (s == null) return "";
        return s.replace("\\", "\\\\")
                .replace("\"", "\\\"")
                .replace("\n", "\\n")
                .replace("\r", "\\r")
                .replace("\t", "\\t");
    }

    private Address findCStringStart(Memory mem, Address hit) throws Exception {
        Address cur = hit;
        for (int back = 0; back < 64; back++) {
            Address prev = cur.subtract(1);
            if (!mem.contains(prev)) break;
            byte b = mem.getByte(prev);
            if (b == 0 || b < 0x09 || (b > 0x0d && b < 0x20) || b > 0x7e) {
                break;
            }
            cur = prev;
        }
        return cur;
    }

    private Function resolveOrNearestFunction(FunctionManager fm, Address addr) {
        Function fn = fm.getFunctionContaining(addr);
        if (fn != null) return fn;
        // Literal pools in ARM/Thumb are placed immediately after or inside the function;
        // check the nearest function starting within 4 KiB before `addr`.
        Function before = getFunctionBefore(addr);
        if (before != null) {
            long dist = addr.subtract(before.getEntryPoint());
            if (dist >= 0 && dist <= 4096) {
                return before;
            }
        }
        return null;
    }

    @Override
    protected void run() throws Exception {
        String[] args = getScriptArgs();
        String outJsonPath = args.length > 0 ? args[0] : "build/ghidra_armcode_raw.json";
        String outDecompPath = args.length > 1 ? args[1] : "build/ghidra_armcode_decompiled.c";

        Memory mem = currentProgram.getMemory();
        FunctionManager fm = currentProgram.getFunctionManager();

        int totalFunctions = fm.getFunctionCount();
        println("[GM1] Program: " + currentProgram.getName() + " | Functions: " + totalFunctions);

        Map<String, List<Map<String, String>>> findings = new LinkedHashMap<>();
        Set<Function> funcsToDecompile = new LinkedHashSet<>();

        for (String needle : TARGET_STRINGS) {
            List<Map<String, String>> hits = new ArrayList<>();
            Address cur = currentProgram.getMinAddress();
            byte[] pattern = needle.getBytes("US-ASCII");
            while (cur != null && !monitor.isCancelled()) {
                Address found = mem.findBytes(cur, pattern, null, true, monitor);
                if (found == null) break;

                Address strStart = findCStringStart(mem, found);
                Set<Address> xrefSources = new LinkedHashSet<>();

                // 1. Direct Ghidra references to strStart
                ReferenceIterator refs = currentProgram.getReferenceManager().getReferencesTo(strStart);
                while (refs.hasNext()) {
                    xrefSources.add(refs.next().getFromAddress());
                }

                // 2. Literal-pool 32-bit LE pointer scan for strStart
                long val = strStart.getOffset();
                byte[] ptrBytes = new byte[] {
                    (byte) (val & 0xff),
                    (byte) ((val >> 8) & 0xff),
                    (byte) ((val >> 16) & 0xff),
                    (byte) ((val >> 24) & 0xff)
                };
                Address pCur = currentProgram.getMinAddress();
                int poolHits = 0;
                while (pCur != null && poolHits < 8 && !monitor.isCancelled()) {
                    Address pFound = mem.findBytes(pCur, ptrBytes, null, true, monitor);
                    if (pFound == null) break;
                    if ((pFound.getOffset() & 3) == 0) {
                        xrefSources.add(pFound);
                        poolHits++;
                    }
                    pCur = pFound.add(4);
                }

                if (xrefSources.isEmpty()) {
                    // Inline Thumb-2 ADR strings live immediately after their owning function
                    Function inlineFn = resolveOrNearestFunction(fm, strStart);
                    Map<String, String> hit = new LinkedHashMap<>();
                    hit.put("string_addr", "0x" + strStart.toString());
                    hit.put("xref_from", inlineFn != null ? "inline_adr" : "");
                    if (inlineFn != null) {
                        hit.put("function_name", inlineFn.getName());
                        hit.put("function_entry", "0x" + inlineFn.getEntryPoint().toString());
                        funcsToDecompile.add(inlineFn);
                    } else {
                        hit.put("function_name", "");
                        hit.put("function_entry", "");
                    }
                    hits.add(hit);
                } else {
                    for (Address fromAddr : xrefSources) {
                        Function fn = resolveOrNearestFunction(fm, fromAddr);
                        Map<String, String> hit = new LinkedHashMap<>();
                        hit.put("string_addr", "0x" + strStart.toString());
                        hit.put("xref_from", "0x" + fromAddr.toString());
                        if (fn != null) {
                            hit.put("function_name", fn.getName());
                            hit.put("function_entry", "0x" + fn.getEntryPoint().toString());
                            funcsToDecompile.add(fn);
                        } else {
                            hit.put("function_name", "");
                            hit.put("function_entry", "");
                        }
                        hits.add(hit);
                    }
                }

                cur = found.add(1);
            }
            findings.put(needle, hits);
            println("[GM1] Needle '" + needle + "': " + hits.size() + " hit(s)");
        }

        // Trace 1-hop callers & callees for each anchor function and queue both for decompilation
        Map<String, Map<String, Object>> callGraph = new LinkedHashMap<>();
        Set<Function> allDecompileTargets = new LinkedHashSet<>(funcsToDecompile);
        for (Function anchor : funcsToDecompile) {
            List<String> callers = new ArrayList<>();
            for (Function c : anchor.getCallingFunctions(monitor)) {
                callers.add(c.getName() + "@0x" + c.getEntryPoint().toString());
                if (allDecompileTargets.size() < 64) {
                    allDecompileTargets.add(c);
                }
            }
            List<String> callees = new ArrayList<>();
            for (Function c : anchor.getCalledFunctions(monitor)) {
                callees.add(c.getName() + "@0x" + c.getEntryPoint().toString());
                if (allDecompileTargets.size() < 64) {
                    allDecompileTargets.add(c);
                }
            }
            Collections.sort(callers);
            Collections.sort(callees);
            Map<String, Object> node = new LinkedHashMap<>();
            node.put("entry", "0x" + anchor.getEntryPoint().toString());
            node.put("callers", callers);
            node.put("callees", callees);
            callGraph.put(anchor.getName(), node);
            println("[GM1] CallGraph " + anchor.getName() + ": " + callers.size()
                    + " caller(s), " + callees.size() + " callee(s)");
        }

        // Write JSON report
        File outJson = new File(outJsonPath);
        if (outJson.getParentFile() != null) outJson.getParentFile().mkdirs();
        try (PrintWriter pw = new PrintWriter(new FileWriter(outJson))) {
            pw.println("{");
            pw.println("  \"program\": \"" + escapeJson(currentProgram.getName()) + "\",");
            pw.println("  \"processor\": \"" + escapeJson(currentProgram.getLanguageID().toString()) + "\",");
            pw.println("  \"min_address\": \"0x" + currentProgram.getMinAddress().toString() + "\",");
            pw.println("  \"max_address\": \"0x" + currentProgram.getMaxAddress().toString() + "\",");
            pw.println("  \"function_count\": " + totalFunctions + ",");
            pw.println("  \"decompiled_function_count\": " + allDecompileTargets.size() + ",");
            pw.println("  \"string_xrefs\": {");
            int kIdx = 0;
            for (Map.Entry<String, List<Map<String, String>>> entry : findings.entrySet()) {
                pw.print("    \"" + escapeJson(entry.getKey()) + "\": [");
                List<Map<String, String>> hits = entry.getValue();
                for (int i = 0; i < hits.size(); i++) {
                    Map<String, String> h = hits.get(i);
                    pw.print("{\"string_addr\": \"" + h.get("string_addr") + "\", "
                           + "\"xref_from\": \"" + h.get("xref_from") + "\", "
                           + "\"function_name\": \"" + escapeJson(h.get("function_name")) + "\", "
                           + "\"function_entry\": \"" + h.get("function_entry") + "\"}");
                    if (i + 1 < hits.size()) pw.print(", ");
                }
                pw.print("]");
                if (++kIdx < findings.size()) pw.println(",");
                else pw.println();
            }
            pw.println("  },");
            pw.println("  \"call_graph\": {");
            int cgIdx = 0;
            for (Map.Entry<String, Map<String, Object>> entry : callGraph.entrySet()) {
                Map<String, Object> node = entry.getValue();
                @SuppressWarnings("unchecked")
                List<String> callers = (List<String>) node.get("callers");
                @SuppressWarnings("unchecked")
                List<String> callees = (List<String>) node.get("callees");
                pw.print("    \"" + escapeJson(entry.getKey()) + "\": {\"entry\": \"" + node.get("entry") + "\", \"callers\": [");
                for (int i = 0; i < callers.size(); i++) {
                    pw.print("\"" + escapeJson(callers.get(i)) + "\"");
                    if (i + 1 < callers.size()) pw.print(", ");
                }
                pw.print("], \"callees\": [");
                for (int i = 0; i < callees.size(); i++) {
                    pw.print("\"" + escapeJson(callees.get(i)) + "\"");
                    if (i + 1 < callees.size()) pw.print(", ");
                }
                pw.print("]}");
                if (++cgIdx < callGraph.size()) pw.println(",");
                else pw.println();
            }
            pw.println("  }");
            pw.println("}");
        }

        // Decompile discovered anchor functions + callers to C
        File outDecomp = new File(outDecompPath);
        if (outDecomp.getParentFile() != null) outDecomp.getParentFile().mkdirs();
        DecompInterface decomp = new DecompInterface();
        decomp.openProgram(currentProgram);
        try (PrintWriter cw = new PrintWriter(new FileWriter(outDecomp))) {
            cw.println("/* Auto-decompiled DMC-GM1 03_armcode.decoded.bin candidate functions & callers */");
            cw.println("/* Functions decompiled: " + allDecompileTargets.size() + " */\n");
            for (Function fn : allDecompileTargets) {
                DecompileResults res = decomp.decompileFunction(fn, 30, monitor);
                cw.println("// ============================================================");
                cw.println("// Function: " + fn.getName() + " @ 0x" + fn.getEntryPoint().toString());
                cw.println("// ============================================================");
                if (res != null && res.decompileCompleted() && res.getDecompiledFunction() != null) {
                    cw.println(res.getDecompiledFunction().getC());
                } else {
                    cw.println("// [decompile failed or timed out]");
                }
                cw.println();
            }
        } finally {
            decomp.dispose();
        }
        println("[GM1] Wrote " + outJsonPath + " and " + outDecompPath + " (" + allDecompileTargets.size() + " decompiled functions)");
    }
}
