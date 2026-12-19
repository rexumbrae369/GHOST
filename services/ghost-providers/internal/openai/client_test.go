package openai
import ( "context"; "net/http"; "net/http/httptest"; "testing" )
func TestCompleteUsesCompatibleEndpoint(t *testing.T) { s:=httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter,r *http.Request){ if r.URL.Path!="/v1/chat/completions" { t.Fatalf("path=%s",r.URL.Path) }; w.Header().Set("Content-Type","application/json"); _,_=w.Write([]byte(`{"model":"m","choices":[{"message":{"role":"assistant","content":"ok"}}]}`)) })); defer s.Close(); got,err:=Client{BaseURL:s.URL}.Complete(context.Background(),"m","ping"); if err!=nil||got!="ok"{t.Fatalf("got=%q err=%v",got,err)} }
