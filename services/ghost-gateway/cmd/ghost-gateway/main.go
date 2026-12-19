package main
import ( "context"; "log"; "net/http"; "os"; "github.com/ghost-tools/ghost/services/ghost-gateway/internal/gateway"; "github.com/ghost-tools/ghost/services/ghost-gateway/internal/router" )
type mock struct{}; func (mock) Complete(_ context.Context, prompt string) (gateway.Completion, error) { return gateway.Completion{Text:prompt, Model:"mock"}, nil }
func main() { address := os.Getenv("GHOST_GATEWAY_ADDR"); if address == "" { address = ":8080" }; r := router.New([]router.Provider{{Name:"mock", Local:true, Healthy:true, EstimatedCostMicros:0}}); log.Fatal(http.ListenAndServe(address, gateway.New(mock{},r).Handler())) }
