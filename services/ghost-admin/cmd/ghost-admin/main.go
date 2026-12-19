package main
import ( "encoding/json"; "flag"; "fmt"; "os" )
func main() { run:=flag.NewFlagSet("approve",flag.ExitOnError); runID:=run.String("run","","run identifier"); step:=run.String("step","","step identifier"); if len(os.Args)<2||os.Args[1]!="approve" { fmt.Fprintln(os.Stderr,"usage: ghost-admin approve --run <id> --step <id>"); os.Exit(2) }; _=run.Parse(os.Args[2:]); if *runID==""||*step=="" { fmt.Fprintln(os.Stderr,"run and step are required"); os.Exit(2) }; _=json.NewEncoder(os.Stdout).Encode(map[string]string{"run":*runID,"step":*step,"status":"approved"}) }
