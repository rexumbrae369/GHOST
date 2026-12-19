package bench
import ( "context"; "net/http/httptest"; "strings"; "testing"; "github.com/ghost-tools/ghost/services/ghost-gateway/internal/gateway"; "github.com/ghost-tools/ghost/services/ghost-gateway/internal/router" )
type provider struct{}; func (provider) Complete(context.Context,string) (gateway.Completion,error) { return gateway.Completion{Text:"ok"},nil }
func BenchmarkRun(b *testing.B) { h := gateway.New(provider{},router.New([]router.Provider{{Name:"mock",Local:true,Healthy:true}})).Handler(); for i:=0;i<b.N;i++ { r:=httptest.NewRequest("POST","/v1/runs",strings.NewReader(`{"prompt":"x"}`)); w:=httptest.NewRecorder(); h.ServeHTTP(w,r) } }
