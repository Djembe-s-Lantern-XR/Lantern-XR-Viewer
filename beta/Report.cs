// Local, user-initiated Windows compatibility and performance summary.
// Only allowlisted hardware properties and numbers enter the preview.
using System;
using System.Diagnostics;
using System.Text;
using System.Text.RegularExpressions;
using System.IO;
using System.Management;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Forms;

class LanternTools {
    static string root=AppDomain.CurrentDomain.BaseDirectory;
    static string exe=Path.Combine(root,"LanternXR-PublicBeta.exe");
    static string local=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"LanternXR-PublicBeta","LanternXR-PublicBeta");
    static string config=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),"LanternXR-PublicBeta","LanternXR-PublicBeta","config");
    static List<string> report=new List<string>();
    static void Add(string line){ report.Add(line); }
    static void Hardware(string model,params string[] fields){
        try{
            using(var query=new ManagementObjectSearcher("SELECT "+String.Join(",",fields)+" FROM "+model)){
                foreach(ManagementObject row in query.Get()){
                    foreach(string field in fields){
                        string value=Convert.ToString(row[field]);
                        if(field=="TotalPhysicalMemory"||field=="AdapterRAM"){
                            double bytes;
                            value=Double.TryParse(value,out bytes)?Math.Round(bytes/1048576)+" MiB"+(field=="AdapterRAM"?" (WMI estimate, may truncate above 4 GiB)":""):"unavailable";
                        }
                        if(value.Length>0 && value.Length<155 && value.IndexOfAny(new[]{'\\','/',':','@','\r','\n'})<0)
                            Add(model.Substring(6)+" "+field+"  "+value.Trim());
                    }
                }
            }
        }catch{Add(model.Substring(6)+"  unavailable");}
    }
    static double[] Values(List<string> lines,string pat){
        var rx=new Regex(pat,RegexOptions.CultureInvariant);
        var result=new List<double>();
        foreach(string line in lines){var m=rx.Match(line);double n;
            if(m.Success && Double.TryParse(m.Groups[1].Value,NumberStyles.AllowDecimalPoint,CultureInfo.InvariantCulture,out n) && n<1000000000)result.Add(n);}
        result.Sort();return result.ToArray();
    }
    static void Metric(List<string> lines,string title,string regex){
        var a=Values(lines,regex);
        if(a.Length>0)Add(title+" mean / peak  "+a.Average().ToString("F2")+" / "+a.Last().ToString("F2"));
    }
    static string Latest(string path,string pattern){
        if(!Directory.Exists(path))return null;
        return Directory.GetFiles(path,pattern).OrderByDescending(f=>File.GetLastWriteTimeUtc(f)).FirstOrDefault();
    }
    static void Read(string file,Action<string> check){
        if(file==null)return;
        using(var fs=new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete)){
            if(fs.Length>16777216)fs.Seek(-16777216,SeekOrigin.End);
            using(var reader=new StreamReader(fs)){string line;while((line=reader.ReadLine())!=null)if(line.Length<32768)check(line);}
        }
    }
    static void Diagnostics(){
        var file=Latest(Path.Combine(local,"data","logs"),"aurora*.log");
        string version=FileVersionInfo.GetVersionInfo(exe).ProductVersion;var frames=new List<string>();var xr=new List<string>();int warn=0,err=0;bool live=false,matched=false;
        string gpu=null;
        Read(file,delegate(string line){
            if(line.Contains(" WARN ")) warn++;
            if(line.Contains(" ERROR ")) err++;
            if(line.Contains("XR world session")||line.Contains("XR controller action set attached"))live=true;
            if(line.Contains(version+" starting"))matched=true;
            if(line.Contains("aurora_viewer::frame_profile] perf summary: fps=")||line.Contains("aurora_viewer::frame_profile] perf settings: "))frames.Add(line);
            var match=Regex.Match(line,@"aurora_render::main_thread\] GPU: ((?:NVIDIA|Intel|AMD|Radeon|Microsoft|Qualcomm)[A-Za-z0-9 ().,+_-]{2,140}) \(Vulkan");
            if(match.Success)gpu=match.Groups[1].Value;
        });
        if(file==null){Add("No beta performance log yet. Run Start Performance Test.");return;}
        Add("Latest beta log, up to 16 MiB. Build matched  "+matched);
        Add(live?"XR session activity present":"No XR session detected in sample");
        if(gpu!=null) Add("Selected Vulkan adapter  "+gpu);
        Add("Warnings / errors in sample  "+warn+" / "+err+" (counts only)");
        var hz=Values(frames,@"perf summary: fps=([0-9.]+)");
        if(hz.Length>0){
            Add("Viewer FPS by reporting interval. Samples  "+hz.Length);
            Add(String.Format("Mean / median / 5th percentile  {0:F1} / {1:F1} / {2:F1}",hz.Average(),(hz[(hz.Length-1)/2]+hz[hz.Length/2])/2,hz[(hz.Length-1)/20]));
            Metric(frames,"Frame ms",@" frame=([0-9.]+)");
            Metric(frames,"Frame interval peak ms",@" max=([0-9.]+)");
            Metric(frames,"GPU ms",@" gpu=([0-9.]+)");
            Metric(frames,"Draw distance m",@" draw_distance=([0-9.]+)");
            Metric(frames,"Avatar limit",@" max_avatars=([0-9.]+)");
            Metric(frames,"Render width",@"perf settings: ([0-9]+)x");
            Metric(frames,"Render height",@"perf settings: [0-9]+x([0-9]+)");
            Add("Slow frames  "+Values(frames,@" slow=([0-9]+)").Sum());
        }else Add("No performance intervals. Start Performance Test and spend time in world.");
        string track=Latest(config,"xr-rehearsal-*.log");
        if(live && track!=null && Math.Abs((File.GetLastWriteTimeUtc(track)-File.GetLastWriteTimeUtc(file)).TotalMinutes)<5){
            Read(track,line=>{if(line.Contains(" viewer_hz="))xr.Add(line);});
            Add("Latest nearby-in-time XR recording. Samples  "+xr.Count);
            Metric(xr,"XR submitted Hz",@" XR ([0-9.]+)/");
            Metric(xr,"System CPU %",@" System ([0-9.]+)%");
            Metric(xr,"Viewer CPU %",@" XR ([0-9.]+)%");
            Metric(xr,"Capture CPU %",@" Capture ([0-9.]+)%");
            Metric(xr,"GPU usage %",@" GPU ([0-9.]+)%");
            Metric(xr,"VRAM used MiB",@" VRAM ([0-9.]+)/");
            Metric(xr,"VRAM total MiB",@" VRAM [0-9.]+/([0-9.]+)");
            Metric(xr,"Main preparation ms",@" main_prepare_ms=([0-9.]+)");
            Metric(xr,"Panel CPU ms",@" quad_cpu_ms=([0-9.]+)");
        }
        foreach(var proc in Process.GetProcessesByName("LanternXR-PublicBeta")){
            try{if(proc.MainModule.FileName.Equals(exe,StringComparison.OrdinalIgnoreCase))Add("Running viewer working set MiB  "+(proc.WorkingSet64/1048576));}catch{}
        }
    }
    [STAThread] static void Main(string[] args){
        System.Threading.Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
        try{
            if(!File.Exists(exe))throw new IOException();
            bool compat=args.Length>0 && args[0]=="system";
            Add("Lantern XR Public Beta 6    "+FileVersionInfo.GetVersionInfo(exe).ProductVersion);
            Hardware("Win32_OperatingSystem","Caption","Version","OSArchitecture");
            Hardware("Win32_Processor","Name");
            Hardware("Win32_ComputerSystem","TotalPhysicalMemory");
            Hardware("Win32_VideoController","Name","DriverVersion","AdapterRAM");
            foreach(string dll in new[]{"vulkan-1.dll","vcruntime140.dll","msvcp140.dll"}){
                Add(dll+"  "+(File.Exists(Path.Combine(Environment.SystemDirectory,dll))?"present":"not found in System32"));
            }
            Add("Library presence does not prove Vulkan device compatibility. OpenXR loader linked into viewer.");
            Diagnostics();
            Add("Omitted metrics are unavailable. Add your graphics preset and test conditions by hand.");
            string reports=Path.Combine(local,"Reports");
            Directory.CreateDirectory(reports);
            string dest=Path.Combine(reports,(compat?"Compatibility-":"Report-")+DateTime.Now.ToString("yyyyMMdd-HHmmss")+".txt");
            File.WriteAllLines(dest,report,Encoding.UTF8);
            if(args.Length==2 && args[1]=="--no-preview")return;
            Process.Start(Path.Combine(Environment.SystemDirectory,"notepad.exe"),"\""+dest+"\"");
        }catch{MessageBox.Show("Unable to prepare a local preview. Check that the ZIP is extracted and the beta files are together.","Lantern XR");}
    }
}